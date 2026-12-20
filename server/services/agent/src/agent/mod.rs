//! The agent (spec §6.10): a question in, an answer with checked citations out.

mod cache;
mod citations;
mod observed;
mod prompt;
mod run;
mod store;

use std::collections::HashSet;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use jiff::Timestamp;
use knowledge_core::period::{Period, resolve_shorthand};
use server_common::api::{AskRequest, AskResponse, Citation};
use server_common::ids::new_event_id;
use server_common::llm::ChatMessage;
use server_common::privacy::Scope;
use server_tools::privacy::{Aliases, clip};
use server_tools::scope::resolve_chats_and_tags;
use server_tools::{SourceInfo, ToolContext, ToolEnv, ToolRegistry};
use tokio_util::sync::CancellationToken;

use crate::error::AgentError;
use cache::{AnswerCache, CacheScope, CachedAnswer, Watermark};
use run::{RunInput, run};
use store::{ConversationState, ConversationStore, Exchange, StoredConversation};

const MAX_QUESTION_CHARS: usize = 4000;
const CITATION_SNIPPET_CHARS: usize = 300;

#[derive(Clone)]
pub(crate) struct Agent {
    env: Arc<ToolEnv>,
    registry: Arc<ToolRegistry>,
    store: ConversationStore,
    cache: AnswerCache,
    cancel: CancellationToken,
}

struct Prepared {
    question: String,
    conversation_id: String,
    existing: Option<StoredConversation>,
    state: ConversationState,
    pinned: Option<Period>,
}

impl Agent {
    pub(crate) fn new(
        env: Arc<ToolEnv>,
        registry: Arc<ToolRegistry>,
        cancel: CancellationToken,
    ) -> Self {
        Self {
            store: ConversationStore::new(env.pool.clone()),
            cache: AnswerCache::new(env.clone()),
            env,
            registry,
            cancel,
        }
    }

    pub(crate) async fn ask(
        &self,
        actor: &str,
        request: AskRequest,
    ) -> Result<AskResponse, AgentError> {
        observed::ask(self.answer(actor, request)).await
    }

    async fn answer(&self, actor: &str, request: AskRequest) -> Result<AskResponse, AgentError> {
        let started = Instant::now();
        let prepared = self.prepare(&request).await?;
        observed::note_conversation(&prepared.conversation_id);
        let cache_scope = CacheScope::new(
            prepared.state.chat_ids.as_deref(),
            prepared.pinned.as_ref(),
            &self.env.zone,
        );

        let mut miss: Option<(Vec<f32>, Watermark)> = None;
        if prepared.existing.is_none() {
            match self
                .consult_cache(&prepared, &cache_scope, request.fresh)
                .await
            {
                Some(Hit::Answer(answer)) => {
                    return self
                        .answer_from_cache(actor, prepared, *answer, started)
                        .await;
                }
                Some(Hit::Miss { vector, watermark }) => miss = Some((vector, watermark)),
                None => {}
            }
        }

        let timeout = self.env.config.agent.answer_timeout_s.max(1);
        let outcome = tokio::time::timeout(
            Duration::from_secs(timeout),
            self.generate(actor, &prepared),
        )
        .await
        .map_err(|_| AgentError::Timeout(timeout))??;
        let Generated {
            output,
            state,
            citations,
            processed_text,
            unverified,
        } = outcome;

        self.store
            .save(Exchange {
                conversation_id: &prepared.conversation_id,
                actor,
                is_new: prepared.existing.is_none(),
                state: &state,
                question: &prepared.question,
                answer_raw: &output.answer,
                citations: &citations,
                model: &output.model,
            })
            .await?;

        if let Some((vector, watermark)) = miss
            && unverified.is_empty()
            && output.tool_calls > 0
        {
            let entry = CachedAnswer {
                raw: output.answer.clone(),
                answer_md: processed_text.clone(),
                citations: citations.clone(),
                unverified: Vec::new(),
                model: output.model.clone(),
            };
            if let Err(error) = self
                .cache
                .store(
                    &prepared.question,
                    &vector,
                    &cache_scope,
                    &watermark,
                    &entry,
                )
                .await
            {
                tracing::warn!(%error, "the answer was not cached");
            }
        }

        observed::note_answered(&observed::Answered {
            tool_calls: output.tool_calls,
            citations: citations.len(),
            unverified: unverified.len(),
            alias: output.alias.as_str(),
        });
        Ok(AskResponse {
            conversation_id: prepared.conversation_id,
            answer_md: processed_text,
            citations,
            unverified_citations: unverified,
            model: output.model,
            cached: false,
            tool_calls: output.tool_calls,
            took_ms: elapsed_ms(started),
        })
    }

    async fn prepare(&self, request: &AskRequest) -> Result<Prepared, AgentError> {
        let question = request.question.trim().to_string();
        if question.is_empty() {
            return Err(AgentError::BadRequest("the question is empty".to_string()));
        }
        if question.chars().count() > MAX_QUESTION_CHARS {
            return Err(AgentError::BadRequest(format!(
                "the question is longer than {MAX_QUESTION_CHARS} characters"
            )));
        }
        let existing = match request
            .conversation_id
            .as_deref()
            .map(str::trim)
            .filter(|id| !id.is_empty())
        {
            Some(id) => Some(self.store.load(id).await?.ok_or_else(|| {
                AgentError::NotFound("there is no such conversation".to_string())
            })?),
            None => None,
        };
        let conversation_id = match (&existing, request.conversation_id.as_deref()) {
            (Some(_), Some(id)) => id.trim().to_string(),
            _ => new_event_id(),
        };
        let mut state = existing
            .as_ref()
            .map(|found| found.state.clone())
            .unwrap_or_default();
        if !request.chats.is_empty() || !request.tags.is_empty() {
            let ids = resolve_chats_and_tags(&self.env.pool, &request.chats, &request.tags).await?;
            if ids.as_ref().is_some_and(Vec::is_empty) {
                return Err(AgentError::NotFound(
                    "no chat matches that scope".to_string(),
                ));
            }
            state.chat_ids = ids;
        }
        if let Some(words) = request
            .period
            .as_deref()
            .map(str::trim)
            .filter(|words| !words.is_empty())
        {
            state.period = Some(words.to_string());
        }
        let pinned = match state.period.as_deref() {
            Some(words) => Some(resolve_shorthand(words, Timestamp::now(), &self.env.zone).ok_or_else(|| {
                AgentError::BadRequest("the period is not understood; write it like \"last week\" or 2026-11-01..2026-11-10".to_string())
            })?),
            None => None,
        };
        Ok(Prepared {
            question,
            conversation_id,
            existing,
            state,
            pinned,
        })
    }

    async fn consult_cache(
        &self,
        prepared: &Prepared,
        scope: &CacheScope,
        fresh: bool,
    ) -> Option<Hit> {
        let vector = match server_tools::embed::embed_query(&self.env.bus, &prepared.question).await
        {
            Ok(vector) => vector,
            Err(error) => {
                tracing::info!(%error, "no embedding: the answer cache is skipped");
                return None;
            }
        };
        let watermark = match self.cache.snapshot(scope.chats.as_deref()).await {
            Ok(watermark) => watermark,
            Err(error) => {
                tracing::warn!(%error, "no cache watermark: the answer cache is skipped");
                return None;
            }
        };
        if !fresh {
            match self.cache.lookup(&vector, scope).await {
                Ok(Some(answer)) => return Some(Hit::Answer(Box::new(answer))),
                Ok(None) => {}
                Err(error) => tracing::warn!(%error, "the answer cache lookup failed"),
            }
        }
        Some(Hit::Miss { vector, watermark })
    }

    async fn answer_from_cache(
        &self,
        actor: &str,
        prepared: Prepared,
        answer: CachedAnswer,
        started: Instant,
    ) -> Result<AskResponse, AgentError> {
        let mut state = prepared.state.clone();
        state.returned.extend(
            answer
                .citations
                .iter()
                .map(|citation| (citation.chat_id, citation.msg_id)),
        );
        state.cap();
        self.store
            .save(Exchange {
                conversation_id: &prepared.conversation_id,
                actor,
                is_new: true,
                state: &state,
                question: &prepared.question,
                answer_raw: &answer.raw,
                citations: &answer.citations,
                model: &answer.model,
            })
            .await?;
        observed::note_cached(answer.citations.len());
        Ok(AskResponse {
            conversation_id: prepared.conversation_id,
            answer_md: answer.answer_md,
            citations: answer.citations,
            unverified_citations: answer.unverified,
            model: answer.model,
            cached: true,
            tool_calls: 0,
            took_ms: elapsed_ms(started),
        })
    }

    async fn generate(&self, actor: &str, prepared: &Prepared) -> Result<Generated, AgentError> {
        let state = &prepared.state;
        let aliases = Arc::new(Mutex::new(Aliases::from_pairs(
            state.aliases.iter().copied(),
        )));
        let ctx = ToolContext::new(self.env.clone(), actor, "agent", aliases)
            .with_scope(state.chat_ids.clone())
            .with_pinned_period(prepared.pinned.clone());

        let scope = match &state.chat_ids {
            Some(ids) => {
                let mut chats: Vec<i64> = ids.clone();
                chats.extend(state.returned.iter().map(|(chat_id, _)| *chat_id));
                chats.sort_unstable();
                chats.dedup();
                Scope::Chats(chats)
            }
            None => Scope::AllChats,
        };
        let history = prepared
            .existing
            .as_ref()
            .map(|found| {
                found
                    .turns
                    .iter()
                    .map(|turn| match turn.role.as_str() {
                        "user" => ChatMessage::user(turn.content.clone()),
                        _ => ChatMessage::assistant(turn.content.clone()),
                    })
                    .collect()
            })
            .unwrap_or_default();
        let output = run(RunInput {
            ctx: &ctx,
            registry: &self.registry,
            cancel: &self.cancel,
            system: prompt::system_prompt(
                ctx.now,
                &self.env.zone,
                state.chat_ids.as_ref().map(Vec::len),
                prepared.pinned.as_ref(),
            ),
            history,
            question: prepared.question.clone(),
            scope,
            max_rounds: self.env.config.agent.max_rounds.max(1),
        })
        .await?;

        let mut returned: HashSet<(i64, i64)> = state.returned.iter().copied().collect();
        returned.extend(output.returned.iter().copied());
        let processed = citations::process(&output.answer, &returned);

        let missing: Vec<(i64, i64)> = processed
            .order
            .iter()
            .filter(|key| !output.infos.contains_key(key))
            .copied()
            .collect();
        let described = if missing.is_empty() {
            Default::default()
        } else {
            server_tools::sources::describe(&self.env.pool, &missing).await?
        };
        let citations: Vec<Citation> = processed
            .order
            .iter()
            .enumerate()
            .map(|(index, key)| {
                let number = u32::try_from(index + 1).unwrap_or(u32::MAX);
                citation(
                    number,
                    *key,
                    output.infos.get(key).or_else(|| described.get(key)),
                )
            })
            .collect();

        let mut next = state.clone();
        next.aliases = ctx
            .aliases
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .pairs();
        next.returned = returned.into_iter().collect();
        next.returned.sort_unstable();
        next.cap();

        Ok(Generated {
            output,
            state: next,
            citations,
            processed_text: processed.text,
            unverified: processed.unverified,
        })
    }
}

struct Generated {
    output: run::RunOutput,
    state: ConversationState,
    citations: Vec<Citation>,
    processed_text: String,
    unverified: Vec<String>,
}

enum Hit {
    Answer(Box<CachedAnswer>),
    Miss {
        vector: Vec<f32>,
        watermark: Watermark,
    },
}

fn citation(number: u32, key: (i64, i64), info: Option<&SourceInfo>) -> Citation {
    match info {
        Some(info) => Citation {
            n: number,
            chat_id: key.0,
            msg_id: key.1,
            chat_title: info.chat_title.clone(),
            date: info.date,
            link: info.link.clone(),
            snippet: clip(&info.snippet, CITATION_SNIPPET_CHARS).0,
        },
        None => Citation {
            n: number,
            chat_id: key.0,
            msg_id: key.1,
            chat_title: key.0.to_string(),
            date: Timestamp::UNIX_EPOCH,
            link: None,
            snippet: String::new(),
        },
    }
}

fn elapsed_ms(started: Instant) -> u64 {
    u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX)
}

#[cfg(test)]
mod tests;

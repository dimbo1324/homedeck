//! The agent loop (guide §10.6): ask the model, run the tools it calls, hand the results back,
//! until it answers in text. Every request is recorded before it leaves; every limit ends in an
//! answer or in a plain error, never in a hang.

mod calls;
mod history;
mod types;

use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use homedeck_ai::chat::{Block, ChatMessage, ChatRequest, ChatResponse, Delta, Role, StopReason};
use homedeck_ai::error::AiError;
use homedeck_ai::profile::{ProviderKind, ToolSupport};
use homedeck_ai::tools::{SourceRef, ToolContext};
use homedeck_core::CancellationToken;

use crate::citations;
use crate::compact::{compact, tokens_of_text};
use crate::error::{AssistantError, Result};
use crate::no_tools;
use crate::prompt::{self, Moment};
use crate::store::{StoredTurn, TurnRole, TurnStatus};
use calls::CallRunner;
use history::messages_of;
use types::add;
pub use types::{Answer, Environment, Event, Question, ToolStep, replay_step};

const MAX_QUESTION_CHARS: usize = 8000;
const TITLE_WORDS: usize = 8;
const TITLE_CHARS: usize = 60;
const BUDGET_NOTE: &str = "The budget for tool results is used up. Answer now with what you have, \
                           and say what is missing.";
const ROUND_NOTE: &str = "No more tool calls are allowed in this answer. Answer now with what \
                          you have, and say what is missing.";

pub fn answer(
    env: &Environment<'_>,
    question: &Question<'_>,
    cancel: &CancellationToken,
    on_event: &mut dyn FnMut(Event),
) -> Result<Answer> {
    guard(env, question)?;
    let store = env.store;
    let conversation = match question.conversation {
        Some(id) => {
            store.get(id)?;
            id.to_string()
        }
        None => store.create(
            &title_of(question.text),
            &env.profile.id,
            &env.profile.model,
            question.now_unix,
        )?,
    };
    store.append_turn(
        &conversation,
        TurnRole::User,
        &[Block::text(question.text.trim())],
        TurnStatus::Ok,
        (None, None),
        question.now_unix,
    )?;
    on_event(Event::Started {
        conversation_id: conversation.clone(),
    });
    let turns = store.turns(&conversation)?;
    let user_seq = turns.last().map_or(0, |turn| turn.seq);
    let settings = env.settings;
    let context = ToolContext {
        now_unix: question.now_unix,
        time_zone: settings.period.time_zone.clone(),
        period_policy: settings.period.policy,
        default_period: settings.period.default.clone(),
        pinned_period: question.pinned_period.map(str::to_string),
        privacy: settings.privacy,
        aliases: store.aliases(&conversation)?,
        output_tokens: settings.limits.tool_output_tokens,
    };
    let moment = Moment {
        now_unix: question.now_unix,
        time_zone: &settings.period.time_zone,
        week_start: &settings.period.week_start,
        policy: settings.period.policy,
        default_period: &settings.period.default,
    };
    let mut run = Run {
        env,
        question,
        cancel,
        on_event,
        conversation,
        user_seq,
        system: prompt::system_prompt(&moment, &env.toolbox.sources_summary()),
        context,
        returned: HashSet::new(),
        steps: Vec::new(),
        input_tokens: 0,
        output_tokens: 0,
        period_required: false,
        partial: String::new(),
        started: Instant::now(),
        tools_unsupported: false,
    };
    run.returned = store.returned_sources(&run.conversation)?;
    let messages = messages_of(&turns);
    if env.profile.supports_tools == ToolSupport::No {
        return run.without_tools(&messages);
    }
    run.with_tools(messages)
}

fn guard(env: &Environment<'_>, question: &Question<'_>) -> Result<()> {
    let profile = env.profile;
    if profile.kind != ProviderKind::Demo && !env.enabled {
        return Err(AssistantError::Disabled);
    }
    profile
        .validate()
        .map_err(|error| AssistantError::BadProfile {
            profile: profile.id.clone(),
            reason: error.to_string(),
        })?;
    if profile.key_required && env.key.is_none_or(str::is_empty) {
        return Err(AssistantError::NoKey {
            profile: profile.id.clone(),
        });
    }
    let text = question.text.trim();
    if text.is_empty() {
        return Err(AssistantError::Invalid("the question is empty".to_string()));
    }
    if text.chars().count() > MAX_QUESTION_CHARS {
        return Err(AssistantError::Invalid(format!(
            "the question is longer than {MAX_QUESTION_CHARS} characters"
        )));
    }
    Ok(())
}

fn title_of(question: &str) -> String {
    let words: Vec<&str> = question.split_whitespace().take(TITLE_WORDS).collect();
    let title: String = words.join(" ").chars().take(TITLE_CHARS).collect();
    if question.split_whitespace().count() > TITLE_WORDS || title.chars().count() == TITLE_CHARS {
        format!("{}…", title.trim_end())
    } else {
        title
    }
}

struct Run<'a, 'e> {
    env: &'a Environment<'a>,
    question: &'a Question<'a>,
    cancel: &'a CancellationToken,
    on_event: &'e mut dyn FnMut(Event),
    conversation: String,
    user_seq: i64,
    system: String,
    context: ToolContext,
    returned: HashSet<SourceRef>,
    steps: Vec<ToolStep>,
    input_tokens: u64,
    output_tokens: u64,
    period_required: bool,
    partial: String,
    started: Instant,
    tools_unsupported: bool,
}

enum Sent {
    Response(Box<ChatResponse>),
    Stopped,
    ToolsRefused,
}

impl Run<'_, '_> {
    fn request(&self, messages: Vec<ChatMessage>, tools: bool) -> ChatRequest {
        ChatRequest {
            model: self.env.profile.model.clone(),
            system: self.system.clone(),
            messages,
            tools: if tools {
                self.env.toolbox.specs()
            } else {
                Vec::new()
            },
            max_output_tokens: self.env.profile.max_output_tokens,
            temperature: None,
        }
    }

    fn budget(&self) -> u64 {
        let window = self.env.profile.context_tokens as f64;
        (window * self.env.settings.limits.context_share) as u64
    }

    fn overhead(&self, tools: bool) -> u64 {
        let specs = if tools {
            serde_json::to_string(&self.env.toolbox.specs()).unwrap_or_default()
        } else {
            String::new()
        };
        tokens_of_text(&self.system)
            + tokens_of_text(&specs)
            + u64::from(self.env.profile.max_output_tokens)
    }

    fn check_clock(&self) -> Result<()> {
        let limit = self.env.settings.limits.answer_timeout_seconds;
        if self.started.elapsed() > Duration::from_secs(limit) {
            return Err(AssistantError::TimedOut { seconds: limit });
        }
        Ok(())
    }

    /// One request: compacted to fit, recorded, sent. A context that is too long is compacted
    /// harder and tried once more.
    fn send(
        &mut self,
        messages: &[ChatMessage],
        tools: bool,
        replace_last: Option<&str>,
    ) -> Result<Sent> {
        let mut share = 1.0f64;
        let mut retried = false;
        loop {
            self.partial.clear();
            let room = ((self.budget().saturating_sub(self.overhead(tools))) as f64 * share) as u64;
            let mut shaped =
                compact(messages, room).map_err(|()| AssistantError::ConversationTooLong)?;
            if let Some(text) = replace_last
                && let Some(last) = shaped.last_mut()
            {
                *last = ChatMessage::user_text(text);
            }
            let request = self.request(shaped, tools);
            if self.env.settings.sent_log.enabled {
                self.env.sent_log.record(
                    &self.conversation,
                    self.user_seq,
                    self.question.now_unix,
                    &request,
                )?;
            }
            let events = &mut *self.on_event;
            let partial = &mut self.partial;
            let result =
                self.env
                    .provider
                    .chat(self.env.key, &request, self.cancel, &mut |delta| {
                        if let Delta::Text(text) = delta {
                            partial.push_str(text);
                            events(Event::Delta(text.to_string()));
                        }
                    });
            match result {
                Ok(response) => return Ok(Sent::Response(Box::new(response))),
                Err(AiError::Cancelled) => return Ok(Sent::Stopped),
                Err(AiError::ContextTooLong { .. }) if !retried => {
                    retried = true;
                    share = 0.5;
                }
                Err(AiError::ContextTooLong { .. }) => {
                    return Err(AssistantError::ConversationTooLong);
                }
                Err(AiError::ToolsUnsupported { .. }) if tools => return Ok(Sent::ToolsRefused),
                Err(error) => return Err(error.into()),
            }
        }
    }

    fn save(
        &mut self,
        role: TurnRole,
        blocks: &[Block],
        status: TurnStatus,
        tokens: (Option<u64>, Option<u64>),
    ) -> Result<StoredTurn> {
        self.env.store.append_turn(
            &self.conversation,
            role,
            blocks,
            status,
            tokens,
            self.question.now_unix,
        )
    }

    fn stopped(&mut self) -> Result<Answer> {
        let mut turn_seq = None;
        if !self.partial.is_empty() {
            let blocks = [Block::text(self.partial.clone())];
            let turn = self.save(
                TurnRole::Assistant,
                &blocks,
                TurnStatus::Cancelled,
                (None, None),
            )?;
            turn_seq = Some(turn.seq);
        }
        Ok(self.answer(self.partial.clone(), Vec::new(), turn_seq, true, None))
    }

    fn answer(
        &self,
        text: String,
        found: Vec<citations::Citation>,
        turn_seq: Option<i64>,
        cancelled: bool,
        stopped: Option<String>,
    ) -> Answer {
        Answer {
            conversation_id: self.conversation.clone(),
            turn_seq,
            text,
            citations: found,
            steps: self.steps.clone(),
            input_tokens: self.input_tokens,
            output_tokens: self.output_tokens,
            period_required: self.period_required,
            cancelled,
            stopped,
            tools_unsupported: self.tools_unsupported,
        }
    }

    fn finish(&mut self, response: &ChatResponse) -> Result<Answer> {
        let text = response.text();
        let blocks: Vec<Block> = response
            .blocks
            .iter()
            .filter(|block| matches!(block, Block::Text { .. }))
            .cloned()
            .collect();
        let status = if matches!(response.stop, StopReason::Refusal) {
            TurnStatus::Error
        } else {
            TurnStatus::Ok
        };
        let turn = self.save(
            TurnRole::Assistant,
            &blocks,
            status,
            (response.usage.input_tokens, response.usage.output_tokens),
        )?;
        let found = citations::check(&text, &self.returned);
        let rows: Vec<(SourceRef, bool)> = found.iter().map(|c| (c.source, c.verified)).collect();
        self.env.store.add_citations(turn.id, &rows)?;
        let stopped = match &response.stop {
            StopReason::EndTurn | StopReason::ToolUse => None,
            StopReason::MaxTokens => Some("max_tokens".to_string()),
            StopReason::Refusal => Some("refusal".to_string()),
            StopReason::Other(reason) => Some(reason.clone()),
        };
        Ok(self.answer(text, found, Some(turn.seq), false, stopped))
    }

    fn with_tools(&mut self, mut messages: Vec<ChatMessage>) -> Result<Answer> {
        let limits = self.env.settings.limits.clone();
        let mut runner = CallRunner {
            toolbox: self.env.toolbox,
            specs: self.env.toolbox.specs(),
            cache: HashMap::new(),
            output_tokens: limits.tool_output_tokens,
        };
        let mut offer_tools = true;
        let mut rounds = 0u32;
        let mut spent_on_tools = 0u64;
        loop {
            if self.cancel.is_cancelled() {
                return self.stopped();
            }
            self.check_clock()?;
            rounds += 1;
            let response = match self.send(&messages, offer_tools, None)? {
                Sent::Response(response) => *response,
                Sent::Stopped => return self.stopped(),
                Sent::ToolsRefused => {
                    self.tools_unsupported = true;
                    return self.without_tools(&messages);
                }
            };
            add(
                response.usage,
                &mut self.input_tokens,
                &mut self.output_tokens,
            );
            let wants_tools = offer_tools
                && response.stop == StopReason::ToolUse
                && response.tool_calls().next().is_some();
            if !wants_tools {
                return self.finish(&response);
            }
            let tokens = (response.usage.input_tokens, response.usage.output_tokens);
            self.save(
                TurnRole::Assistant,
                &response.blocks,
                TurnStatus::Ok,
                tokens,
            )?;
            messages.push(ChatMessage {
                role: Role::Assistant,
                blocks: response.blocks.clone(),
            });
            let mut results = Vec::new();
            let mut sources = Vec::new();
            let called: Vec<(String, String, serde_json::Value)> = response
                .tool_calls()
                .map(|(id, name, arguments)| (id.to_string(), name.to_string(), arguments.clone()))
                .collect();
            for (index, (id, name, arguments)) in called.iter().enumerate() {
                if index >= limits.max_calls_per_round as usize {
                    results.push(Block::ToolResult {
                        call_id: id.clone(),
                        content: format!(
                            "skipped: at most {} tool calls are run per round",
                            limits.max_calls_per_round
                        ),
                        is_error: true,
                    });
                    continue;
                }
                let done = runner.run(id, name, arguments, &mut self.context, &mut *self.on_event);
                self.env
                    .store
                    .save_aliases(&self.conversation, &self.context.aliases)?;
                spent_on_tools += done.tokens;
                if done.period_required && !self.period_required {
                    self.period_required = true;
                    (self.on_event)(Event::PeriodRequired);
                }
                for source in &done.citations {
                    self.returned.insert(*source);
                    sources.push((*source, true));
                }
                (self.on_event)(Event::ToolFinished(done.step.clone()));
                self.steps.push(done.step);
                results.push(done.block);
            }
            let exhausted = spent_on_tools * 2 > self.budget();
            if rounds >= limits.max_rounds || exhausted {
                results.push(Block::text(if exhausted {
                    BUDGET_NOTE
                } else {
                    ROUND_NOTE
                }));
                offer_tools = false;
            }
            let tool_turn = self.save(TurnRole::Tool, &results, TurnStatus::Ok, (None, None))?;
            self.env.store.add_citations(tool_turn.id, &sources)?;
            messages.push(ChatMessage {
                role: Role::User,
                blocks: results,
            });
        }
    }

    fn without_tools(&mut self, messages: &[ChatMessage]) -> Result<Answer> {
        (self.on_event)(Event::NoToolsMode);
        let materials = no_tools::gather(
            self.question.text.trim(),
            self.env.toolbox,
            &mut self.context,
        );
        self.env
            .store
            .save_aliases(&self.conversation, &self.context.aliases)?;
        let mut sources = Vec::new();
        for (name, arguments, output) in &materials.tool_calls {
            let step = ToolStep {
                name: name.clone(),
                arguments: arguments.clone(),
                summary: types::describe(name, arguments),
                outcome: types::outcome_of(output),
                is_error: output.is_error,
                hits: output.citations.len(),
            };
            (self.on_event)(Event::ToolFinished(step.clone()));
            self.steps.push(step);
        }
        for source in &materials.citations {
            self.returned.insert(*source);
            sources.push((*source, true));
        }
        if materials.period_required {
            self.period_required = true;
            (self.on_event)(Event::PeriodRequired);
        }
        let tool_turn = self.save(TurnRole::Tool, &[], TurnStatus::Ok, (None, None))?;
        self.env.store.add_citations(tool_turn.id, &sources)?;
        if self.cancel.is_cancelled() {
            return self.stopped();
        }
        let response = match self.send(messages, false, Some(&materials.message))? {
            Sent::Response(response) => *response,
            Sent::Stopped | Sent::ToolsRefused => return self.stopped(),
        };
        add(
            response.usage,
            &mut self.input_tokens,
            &mut self.output_tokens,
        );
        self.finish(&response)
    }
}

#[cfg(test)]
mod fakes;
#[cfg(test)]
mod tests;

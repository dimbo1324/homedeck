//! The tool loop: ask the model, run the tools it calls, hand the results back, until it answers
//! in text. Rounds are bounded; the answer's deadline is the caller's.
//!
//! Privacy travels with the loop. The alias is checked before the first call, and again after
//! every round with every chat the tools have shown so far: the moment one of them is
//! `local_only`, the rest of the answer runs on a local model, and it never goes back to a
//! cloud one. A result is always seen by a model that was checked after the result existed.

use std::collections::{BTreeSet, HashMap, HashSet};

use serde_json::{Value, json};
use server_common::llm::{ChatMessage, ChatRequest, ToolCall};
use server_common::logging::{note, observe};
use server_common::privacy::{CheckedAlias, ModelAlias, Scope, check};
use server_common::process;
use server_tools::{SourceInfo, ToolContext, ToolOutcome, ToolRegistry};
use tokio_util::sync::CancellationToken;

use super::prompt::FINAL_ROUND_NOTE;
use crate::error::AgentError;

const MAX_CALLS_PER_ROUND: usize = 4;
const ANSWER_MAX_TOKENS: u32 = 2000;

pub(super) struct RunInput<'a> {
    pub ctx: &'a ToolContext,
    pub registry: &'a ToolRegistry,
    pub cancel: &'a CancellationToken,
    pub system: String,
    pub history: Vec<ChatMessage>,
    pub question: String,
    pub scope: Scope,
    pub max_rounds: u32,
}

pub(super) struct RunOutput {
    pub answer: String,
    pub model: String,
    pub tool_calls: usize,
    pub returned: HashSet<(i64, i64)>,
    pub infos: HashMap<(i64, i64), SourceInfo>,
    pub alias: ModelAlias,
}

struct Seen {
    returned: HashSet<(i64, i64)>,
    infos: HashMap<(i64, i64), SourceInfo>,
    chats: BTreeSet<i64>,
}

impl Seen {
    fn absorb(&mut self, outcome: &ToolOutcome) {
        for source in &outcome.sources {
            let key = (source.chat_id, source.msg_id);
            self.returned.insert(key);
            self.infos.entry(key).or_insert_with(|| source.clone());
        }
        self.chats.extend(outcome.chats.iter().copied());
    }
}

fn error_content(code: &str, message: &str) -> String {
    json!({ "error": code, "message": message }).to_string()
}

struct ToolFailure {
    code: &'static str,
    message: String,
}

impl std::fmt::Display for ToolFailure {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.code)
    }
}

async fn call_tool(
    ctx: &ToolContext,
    registry: &ToolRegistry,
    call: &ToolCall,
) -> Result<ToolOutcome, ToolFailure> {
    let arguments = call.function.arguments.trim();
    let args: Value = if arguments.is_empty() {
        json!({})
    } else {
        serde_json::from_str(arguments).map_err(|_| ToolFailure {
            code: "bad_request",
            message: "the arguments are not valid JSON".to_string(),
        })?
    };
    let outcome = registry
        .call(ctx, &call.function.name, args)
        .await
        .map_err(|error| ToolFailure {
            code: error.code(),
            message: error.to_string(),
        })?;
    note("sources", outcome.sources.len());
    note("chats", outcome.chats.len());
    Ok(outcome)
}

async fn execute(
    ctx: &ToolContext,
    registry: &ToolRegistry,
    call: &ToolCall,
    seen: &mut Seen,
) -> String {
    let name = if registry.contains(&call.function.name) {
        call.function.name.as_str()
    } else {
        "unknown"
    };
    let span = process!(debug, "agent.tool", tool = name);
    match observe(span, call_tool(ctx, registry, call)).await {
        Ok(outcome) => {
            seen.absorb(&outcome);
            outcome.value.to_string()
        }
        Err(failure) => {
            tracing::info!(tool = name, reason = failure.code, "a tool call failed");
            error_content(failure.code, &failure.message)
        }
    }
}

async fn recheck(
    ctx: &ToolContext,
    alias: CheckedAlias,
    chats: &BTreeSet<i64>,
) -> Result<CheckedAlias, AgentError> {
    if alias.alias().is_local() || chats.is_empty() {
        return Ok(alias);
    }
    let scope = Scope::Chats(chats.iter().copied().collect());
    let rechecked = check(ModelAlias::Smart, &scope, ctx.env.lookup.as_ref())
        .await
        .map_err(|error| AgentError::Internal(error.to_string()))?;
    if rechecked.alias().is_local() {
        tracing::info!(
            alias = rechecked.as_str(),
            "a local_only chat appeared; the rest runs locally"
        );
        return Ok(rechecked);
    }
    Ok(alias)
}

pub(super) async fn run(input: RunInput<'_>) -> Result<RunOutput, AgentError> {
    let ctx = input.ctx;
    let mut alias = check(ModelAlias::Smart, &input.scope, ctx.env.lookup.as_ref())
        .await
        .map_err(|error| AgentError::Internal(error.to_string()))?;
    let mut seen = Seen {
        returned: HashSet::new(),
        infos: HashMap::new(),
        chats: BTreeSet::new(),
    };
    let mut messages = vec![ChatMessage::system(input.system)];
    messages.extend(input.history);
    messages.push(ChatMessage::user(input.question));
    let tools = input.registry.openai_tools();
    let mut tool_calls = 0usize;
    let tags = vec!["service:agent".to_string(), "task:ask".to_string()];

    for _ in 0..input.max_rounds {
        if input.cancel.is_cancelled() {
            return Err(AgentError::ShuttingDown);
        }
        let request = ChatRequest {
            messages: messages.clone(),
            tools: tools.clone(),
            temperature: Some(0.2),
            max_tokens: Some(ANSWER_MAX_TOKENS),
            tags: tags.clone(),
            ..ChatRequest::default()
        };
        let response = ctx.env.llm.chat(alias, request).await?;
        let calls = response.message.tool_calls.clone().unwrap_or_default();
        if calls.is_empty() {
            let text = response.text().to_string();
            return finish(&text, response.model, tool_calls, seen, alias);
        }
        messages.push(response.message.clone());
        for (index, call) in calls.iter().enumerate() {
            let content = if index < MAX_CALLS_PER_ROUND {
                tool_calls += 1;
                execute(ctx, input.registry, call, &mut seen).await
            } else {
                error_content("bad_request", "too many tool calls at once; ask for fewer")
            };
            messages.push(ChatMessage::tool(call.id.clone(), content));
        }
        alias = recheck(ctx, alias, &seen.chats).await?;
    }

    if input.cancel.is_cancelled() {
        return Err(AgentError::ShuttingDown);
    }
    messages.push(ChatMessage::user(FINAL_ROUND_NOTE));
    let request = ChatRequest {
        messages,
        temperature: Some(0.2),
        max_tokens: Some(ANSWER_MAX_TOKENS),
        tags,
        ..ChatRequest::default()
    };
    let response = ctx.env.llm.chat(alias, request).await?;
    let text = response.text().to_string();
    finish(&text, response.model, tool_calls, seen, alias)
}

fn finish(
    text: &str,
    model: String,
    tool_calls: usize,
    seen: Seen,
    alias: CheckedAlias,
) -> Result<RunOutput, AgentError> {
    let answer = text.trim().to_string();
    if answer.is_empty() {
        return Err(AgentError::Upstream(
            "the model returned an empty answer".to_string(),
        ));
    }
    Ok(RunOutput {
        answer,
        model,
        tool_calls,
        returned: seen.returned,
        infos: seen.infos,
        alias: alias.alias(),
    })
}

#[cfg(test)]
mod tests;

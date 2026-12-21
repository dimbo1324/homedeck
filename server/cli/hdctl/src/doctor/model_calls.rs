//! With `--models`: one tiny call per model alias through LiteLLM, which is the only way to
//! learn that a provider key was refused or its free quota is spent. The question is fixed and
//! carries no chat text; what comes back is dropped, and the key is never printed.

use std::time::Duration;

use server_common::llm::{ChatMessage, ChatRequest, LlmClient};
use server_common::privacy::{CheckedAlias, ModelAlias};
use server_common::secret::SecretString;

use super::finding::{Finding, Group};
use super::stack::{has_profile, parse_profiles};
use crate::layout::{Layout, Mode};

const CALL_TIMEOUT: Duration = Duration::from_secs(60);
const QUESTION: &str = "Reply with the single word: ok";
const REPLY_TOKENS: u32 = 8;
const CONTAINER_LITELLM: &str = "http://litellm:4000";

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum CallOutcome {
    Answered { model: String, elapsed_ms: u64 },
    Failed(String),
    NotServed(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct AliasResult {
    pub(crate) alias: &'static str,
    pub(crate) outcome: CallOutcome,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ModelCallFacts {
    NotAsked,
    NotChecked(String),
    Called(Vec<AliasResult>),
}

pub(crate) fn aliases(local_model: bool) -> Vec<ModelAlias> {
    let mut list = vec![ModelAlias::Smart, ModelAlias::Small];
    if local_model {
        list.extend([ModelAlias::SmartLocal, ModelAlias::LocalSmall]);
    }
    list
}

fn litellm_url(layout: &Layout) -> Option<String> {
    match layout.value("LITELLM_URL") {
        Some(url) => Some(url.trim_end_matches('/').to_string()),
        None if layout.mode == Mode::Container => Some(CONTAINER_LITELLM.to_string()),
        None => None,
    }
}

pub(crate) fn ai_profile_is_on(layout: &Layout) -> bool {
    layout
        .value("COMPOSE_PROFILES")
        .is_some_and(|profiles| has_profile(&parse_profiles(profiles), "ai"))
}

pub(crate) async fn gather(layout: &Layout, asked: bool) -> ModelCallFacts {
    if !asked {
        return ModelCallFacts::NotAsked;
    }
    if !ai_profile_is_on(layout) {
        return ModelCallFacts::NotChecked(
            "the ai profile is not in COMPOSE_PROFILES, so no LiteLLM runs".to_string(),
        );
    }
    let Some(url) = litellm_url(layout) else {
        return ModelCallFacts::NotChecked(
            "LiteLLM publishes no port on the host; run: docker compose exec agent hdctl doctor --models"
                .to_string(),
        );
    };
    let Some(key) = layout.read_secret_text("litellm_key") else {
        return ModelCallFacts::NotChecked(
            "the litellm_key secret is not readable here; run: docker compose exec agent hdctl doctor --models"
                .to_string(),
        );
    };
    let client = match LlmClient::new(&url, SecretString::new(key), CALL_TIMEOUT) {
        Ok(client) => client,
        Err(_) => return ModelCallFacts::NotChecked("cannot build an HTTP client".to_string()),
    };
    let local_model = layout
        .value("HOMEDECK_LOCAL_MODEL")
        .is_some_and(|mode| mode.eq_ignore_ascii_case("on"));
    let mut results = Vec::new();
    for alias in aliases(local_model) {
        results.push(call_one(&client, alias).await);
    }
    ModelCallFacts::Called(results)
}

async fn call_one(client: &LlmClient, alias: ModelAlias) -> AliasResult {
    let checked = CheckedAlias::without_chat_data(alias);
    if checked.alias() != alias {
        return AliasResult {
            alias: alias.as_str(),
            outcome: CallOutcome::NotServed(
                "this process does not see HOMEDECK_LOCAL_MODEL=on; run it where the services run"
                    .to_string(),
            ),
        };
    }
    let request = ChatRequest {
        messages: vec![ChatMessage::user(QUESTION)],
        max_tokens: Some(REPLY_TOKENS),
        temperature: Some(0.0),
        tags: vec!["service:hdctl".to_string(), "task:doctor".to_string()],
        ..ChatRequest::default()
    };
    let outcome = match client.chat(checked, request).await {
        Ok(response) => CallOutcome::Answered {
            model: response.model,
            elapsed_ms: u64::try_from(response.elapsed.as_millis()).unwrap_or(u64::MAX),
        },
        Err(error) => CallOutcome::Failed(error.to_string()),
    };
    AliasResult {
        alias: alias.as_str(),
        outcome,
    }
}

/// What a failed call means for the owner, from the words of the gateway's error.
pub(crate) fn explain(error: &str) -> (&'static str, &'static str) {
    if error.contains("answered 401") || error.contains("answered 403") {
        (
            "the gateway refused its own key",
            "check litellm_key.txt in the secrets folder is the one LiteLLM was started with, then docker compose up -d --force-recreate litellm agent",
        )
    } else if error.contains("answered 429") {
        (
            "every provider of the chain is over its limit",
            "wait, or put another provider's key into its secret file (the runbook's \"Change a token or a key\")",
        )
    } else if error.contains("answered 400") || error.contains("answered 404") {
        (
            "the gateway does not know this alias or refused the call",
            "check LITELLM_CONFIG in .env names the file that defines it (config.yaml with a local model, config.cloud.yaml without), then docker compose up -d litellm",
        )
    } else if error.contains("answered 5") {
        (
            "the gateway or every provider behind it failed",
            "docker compose logs --tail 50 litellm (in server/deploy): a provider key refused or an outage shows there",
        )
    } else if error.contains("not reachable") {
        (
            "the gateway is not reachable",
            "docker compose ps litellm, then its logs",
        )
    } else if error.contains("in time") {
        (
            "no answer in time",
            "a provider is slow or down; run it again, then docker compose logs --tail 50 litellm",
        )
    } else {
        (
            "the call failed",
            "docker compose logs --tail 50 litellm (in server/deploy)",
        )
    }
}

pub(crate) fn judge(facts: &ModelCallFacts) -> Vec<Finding> {
    let group = Group::ModelCalls;
    let results = match facts {
        ModelCallFacts::NotAsked => {
            return vec![Finding::not_checked(
                "model_calls.asked",
                group,
                "Model calls",
                "not tried; add --models to make one tiny call per alias (it uses a few tokens of each provider)",
            )];
        }
        ModelCallFacts::NotChecked(reason) => {
            return vec![Finding::not_checked(
                "model_calls.asked",
                group,
                "Model calls",
                reason.clone(),
            )];
        }
        ModelCallFacts::Called(results) => results,
    };
    results
        .iter()
        .map(|result| {
            let title = format!("Model alias {}", result.alias);
            match &result.outcome {
                CallOutcome::Answered { model, elapsed_ms } => Finding::ok(
                    "model_calls.alias",
                    group,
                    title,
                    format!("answered in {elapsed_ms} ms through {model}"),
                ),
                CallOutcome::NotServed(reason) => {
                    Finding::not_checked("model_calls.alias", group, title, reason.clone())
                }
                CallOutcome::Failed(error) => {
                    let (what, fix) = explain(error);
                    Finding::problem("model_calls.alias", group, title, what, fix)
                }
            }
        })
        .collect()
}

#[cfg(test)]
mod tests;

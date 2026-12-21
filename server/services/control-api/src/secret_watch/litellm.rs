//! The model providers' keys, tried by LiteLLM's own health check (it makes one tiny call
//! to every model of its list). A provider's error text may quote part of a key, so it is
//! classified here and dropped; it never reaches a log, a report or a message.

use std::time::Duration;

use serde_json::Value;

use super::decision::{Finding, Verdict};
use crate::state::AppState;

const TIMEOUT: Duration = Duration::from_secs(240);

const PROVIDERS: [(&str, &str); 4] = [
    ("gemini", "gemini_api_key"),
    ("groq", "groq_api_key"),
    ("openrouter", "openrouter_api_key"),
    ("mistral", "mistral_api_key"),
];

pub(super) fn classify(error: &str) -> Verdict {
    let text = error.to_lowercase();
    let missing = text.contains("api_key client option")
        || text.contains("no api key")
        || text.contains("api key not set")
        || text.contains("must be set")
        || text.contains("missing api key");
    if missing {
        return Verdict::NotSet;
    }
    let refused = [
        "401",
        "403",
        "unauthorized",
        "unauthorised",
        "invalid",
        "incorrect",
        "authentication",
        "permission",
        "expired",
        "revoked",
    ]
    .iter()
    .any(|word| text.contains(word));
    if refused {
        Verdict::Rejected
    } else {
        Verdict::Unknown
    }
}

fn provider_of(entry: &Value) -> Option<&str> {
    let model = entry.get("model").and_then(Value::as_str)?;
    model.split('/').next()
}

/// One finding per provider that appears in LiteLLM's answer: valid when any of its models
/// answered, else the strongest verdict among its errors (rejected, then not set, then unknown).
pub(super) fn findings(health: &Value) -> Vec<Finding> {
    let list = |key: &str| {
        health
            .get(key)
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
    };
    let healthy = list("healthy_endpoints");
    let unhealthy = list("unhealthy_endpoints");
    let mut found = Vec::new();
    for (provider, secret) in PROVIDERS {
        if healthy
            .iter()
            .any(|entry| provider_of(entry) == Some(provider))
        {
            found.push(Finding {
                name: secret.to_string(),
                verdict: Verdict::Valid,
            });
            continue;
        }
        let verdicts: Vec<Verdict> = unhealthy
            .iter()
            .filter(|entry| provider_of(entry) == Some(provider))
            .map(|entry| classify(entry.get("error").and_then(Value::as_str).unwrap_or("")))
            .collect();
        if verdicts.is_empty() {
            continue;
        }
        let verdict = [Verdict::Rejected, Verdict::NotSet]
            .into_iter()
            .find(|wanted| verdicts.contains(wanted))
            .unwrap_or(Verdict::Unknown);
        found.push(Finding {
            name: secret.to_string(),
            verdict,
        });
    }
    found
}

/// Asks LiteLLM; a failure to ask is no finding at all, so nothing is alerted or cleared.
pub(super) async fn probe(state: &AppState) -> Vec<Finding> {
    let key = match state.env.litellm_key() {
        Ok(key) => key,
        Err(error) => {
            tracing::warn!(%error, "the secret check has no LiteLLM key to ask with");
            return Vec::new();
        }
    };
    let url = format!("{}/health", state.env.litellm_url.trim_end_matches('/'));
    let sent = state
        .http
        .get(url)
        .bearer_auth(key.expose())
        .timeout(TIMEOUT)
        .send()
        .await;
    let response = match sent {
        Ok(response) if response.status().is_success() => response,
        Ok(response) => {
            tracing::warn!(
                status = response.status().as_u16(),
                "LiteLLM refused the health check"
            );
            return Vec::new();
        }
        Err(error) => {
            tracing::warn!(timeout = error.is_timeout(), "LiteLLM could not be asked");
            return Vec::new();
        }
    };
    match response.json::<Value>().await {
        Ok(body) => findings(&body),
        Err(_) => {
            tracing::warn!("LiteLLM's health answer could not be read");
            Vec::new()
        }
    }
}

#[cfg(test)]
mod tests;

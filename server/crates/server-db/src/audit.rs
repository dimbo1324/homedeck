//! `audit_log`: every action from the bot, the CLI, MCP and the scheduler (spec §6.12).
//! Parameters are stored without codes, passwords, phone numbers or tokens: the caller
//! passes [`redact_params`]'s output, never raw request bodies.

use serde_json::Value;
use sqlx::PgPool;

use crate::Result;

const SECRET_KEYS: [&str; 6] = ["code", "password", "phone", "token", "api_hash", "hash"];

pub async fn record(
    pool: &PgPool,
    actor: &str,
    channel: &str,
    action: &str,
    params: Value,
    result: &str,
) -> Result<()> {
    sqlx::query(
        "INSERT INTO audit_log (actor, channel, action, params, result) VALUES ($1, $2, $3, $4, $5)",
    )
    .bind(actor)
    .bind(channel)
    .bind(action)
    .bind(redact_params(params))
    .bind(result)
    .execute(pool)
    .await?;
    Ok(())
}

/// Replaces the value of every key that may hold a secret, at any depth.
pub fn redact_params(params: Value) -> Value {
    match params {
        Value::Object(map) => Value::Object(
            map.into_iter()
                .map(|(key, value)| {
                    let lowered = key.to_ascii_lowercase();
                    if SECRET_KEYS.iter().any(|secret| lowered.contains(secret)) {
                        (key, Value::String("<redacted>".to_string()))
                    } else {
                        (key, redact_params(value))
                    }
                })
                .collect(),
        ),
        Value::Array(items) => Value::Array(items.into_iter().map(redact_params).collect()),
        other => other,
    }
}

#[cfg(test)]
mod tests;

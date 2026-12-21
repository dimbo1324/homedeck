//! The daily pass: gather the verdicts, decide what to say, say it, remember what was said.

use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use server_common::SecretString;
use server_common::api::{BotTokenReport, SecretView, SecretsReport};
use server_common::config::SECRET_NAMES;
use server_common::logging::{note, observe};
use server_common::process;
use server_db::Result;
use server_db::settings;

use super::decision::{Action, Finding, Memory, Verdict, decide};
use super::{litellm, telegram};
use crate::state::AppState;

const MEMORY_KEY: &str = "secrets.state";
const BOT_REPORT_KEY: &str = "secrets.bot_token.report";
const CHECKED_KEY: &str = "secrets.checked_at";
const BOT_REPORT_FRESH_HOURS: i64 = 36;

#[derive(Debug, Serialize, Deserialize)]
struct StoredBotReport {
    verdict: Verdict,
    at: Timestamp,
}

fn parse_verdict(text: &str) -> Verdict {
    match text {
        "valid" => Verdict::Valid,
        "rejected" => Verdict::Rejected,
        _ => Verdict::Unknown,
    }
}

/// The bot's answer about its own token; read by the next pass.
pub(crate) async fn record_bot_token(state: &AppState, report: &BotTokenReport) -> Result<()> {
    let stored = StoredBotReport {
        verdict: parse_verdict(&report.verdict),
        at: Timestamp::now(),
    };
    settings::set(&state.pool, BOT_REPORT_KEY, &stored).await
}

async fn bot_finding(state: &AppState, now: Timestamp) -> Finding {
    let stored = settings::get::<StoredBotReport>(&state.pool, BOT_REPORT_KEY)
        .await
        .ok()
        .flatten();
    let verdict = match stored {
        Some(report)
            if (now.as_second() - report.at.as_second()) <= BOT_REPORT_FRESH_HOURS * 3600 =>
        {
            report.verdict
        }
        _ => Verdict::Unknown,
    };
    Finding {
        name: "bot_token".to_string(),
        verdict,
    }
}

async fn load_memory(state: &AppState) -> Memory {
    match settings::get::<Memory>(&state.pool, MEMORY_KEY).await {
        Ok(found) => found.unwrap_or_default(),
        Err(error) => {
            tracing::warn!(%error, "could not read what the secret check said before");
            Memory::default()
        }
    }
}

pub(crate) async fn run(state: &AppState) -> Result<String> {
    let span = process!("control.secret_check");
    observe(span, async {
        let key = state.env.litellm_key();
        if let Err(error) = &key {
            tracing::warn!(%error, "the secret check has no LiteLLM key to ask with");
        }
        pass(state, key.ok().as_ref()).await
    })
    .await
}

/// One pass; without a LiteLLM key nothing is said about the providers' keys.
pub(crate) async fn pass(state: &AppState, litellm_key: Option<&SecretString>) -> Result<String> {
    let now = Timestamp::now();
    let mut findings = vec![bot_finding(state, now).await];
    let snapshot = crate::collector::snapshot(state).await;
    findings.push(Finding {
        name: "telegram_session".to_string(),
        verdict: telegram::verdict(snapshot.as_ref(), now),
    });
    if let Some(key) = litellm_key {
        findings.extend(litellm::probe(state, key).await);
    }

    let before = load_memory(state).await;
    let mut memory = before.clone();
    for finding in &findings {
        memory.observe(finding, &now.to_string());
    }
    let today = now.to_zoned(state.zone.clone()).date();
    let due = decide(
        &memory,
        &findings,
        today,
        &state.config.secrets.expiries(),
        state.config.secrets.warn_days,
    );
    let mut raised = 0_u32;
    for action in &due {
        if raise(state, action).await {
            memory.remember(action);
            raised += 1;
        }
    }
    if memory != before {
        settings::set(&state.pool, MEMORY_KEY, &memory).await?;
    }
    settings::set(&state.pool, CHECKED_KEY, &now).await?;
    let count = |wanted: Verdict| findings.iter().filter(|f| f.verdict == wanted).count();
    note("valid", count(Verdict::Valid));
    note("rejected", count(Verdict::Rejected));
    note("unknown", count(Verdict::Unknown));
    note("raised", raised);
    Ok(format!(
        "{} secrets checked, {} valid, {} refused, {raised} alerts",
        findings.len(),
        count(Verdict::Valid),
        count(Verdict::Rejected)
    ))
}

async fn raise(state: &AppState, action: &Action) -> bool {
    let span = process!("control.alert", alert = action.code());
    let sent = observe(
        span,
        state.bus.alert(
            action.level(),
            action.code(),
            action.text(),
            action.details(),
        ),
    )
    .await;
    match sent {
        Ok(()) => true,
        Err(error) => {
            tracing::warn!(%error, alert = action.code(), "could not raise a secret alert");
            false
        }
    }
}

pub(crate) async fn statuses(state: &AppState) -> Result<SecretsReport> {
    let memory = load_memory(state).await;
    let checked_at = settings::get::<Timestamp>(&state.pool, CHECKED_KEY).await?;
    let today = Timestamp::now().to_zoned(state.zone.clone()).date();
    let expiries = state.config.secrets.expiries();
    let secrets = SECRET_NAMES
        .iter()
        .map(|name| {
            let entry = memory.0.get(*name).cloned().unwrap_or_default();
            let date = expiries.get(*name);
            SecretView {
                name: (*name).to_string(),
                verdict: entry.verdict.as_str().to_string(),
                since: entry.since,
                expires_on: date.map(ToString::to_string),
                days_left: date.map(|date| i64::from((*date - today).get_days())),
            }
        })
        .collect();
    Ok(SecretsReport {
        checked_at,
        secrets,
    })
}

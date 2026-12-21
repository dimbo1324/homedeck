//! What a cleanup leaves behind: the audit records before and after it, and the alert that
//! tells the owner how it ended. Never a path, a title or a message.

use serde_json::{Value, json};
use server_common::api::{CleanupResult, CleanupStepResult, CleanupTarget};
use server_common::events::AlertLevel;

use super::error::CleanupError;
use crate::auth::Caller;
use crate::state::AppState;

pub(crate) const ALERT_CODE: &str = "cleanup_finished";

pub(crate) fn names(targets: &[CleanupTarget]) -> Vec<&'static str> {
    targets.iter().map(|target| target.as_str()).collect()
}

fn step_json(step: &CleanupStepResult) -> Value {
    json!({
        "target": step.target.as_str(),
        "outcome": step.outcome,
        "items": step.items,
        "bytes": step.bytes,
        "reason": step.reason,
    })
}

pub(crate) async fn audit_started(
    state: &AppState,
    caller: &Caller,
    targets: &[CleanupTarget],
) -> Result<(), CleanupError> {
    server_db::audit::record(
        &state.pool,
        &caller.actor,
        &caller.channel,
        "cleanup.started",
        json!({ "targets": names(targets) }),
        "started",
    )
    .await?;
    Ok(())
}

pub(crate) async fn audit_finished(
    state: &AppState,
    caller: &Caller,
    targets: &[CleanupTarget],
    result: &CleanupResult,
) {
    let steps: Vec<Value> = result.steps.iter().map(step_json).collect();
    let recorded = server_db::audit::record(
        &state.pool,
        &caller.actor,
        &caller.channel,
        "cleanup.finished",
        json!({ "targets": names(targets), "steps": steps }),
        &result.outcome,
    )
    .await;
    if let Err(error) = recorded {
        tracing::error!(%error, "could not write the audit record of a finished cleanup");
    }
}

fn russian_name(target: CleanupTarget) -> &'static str {
    match target {
        CleanupTarget::Database => "база данных",
        CleanupTarget::Logs => "логи",
        CleanupTarget::Backups => "резервные копии",
        CleanupTarget::Archive => "архив переписок",
        CleanupTarget::Exports => "экспорты",
    }
}

pub(crate) fn summary(result: &CleanupResult) -> String {
    let done: Vec<&str> = result
        .steps
        .iter()
        .filter(|step| step.outcome == "ok")
        .map(|step| russian_name(step.target))
        .collect();
    let failed: Vec<&str> = result
        .steps
        .iter()
        .filter(|step| step.outcome == "failed")
        .map(|step| russian_name(step.target))
        .collect();
    let megabytes: u64 = result
        .steps
        .iter()
        .filter(|step| step.outcome == "ok")
        .map(|step| step.bytes)
        .sum::<u64>()
        / (1024 * 1024);
    match result.outcome.as_str() {
        "ok" => format!(
            "Очистка выполнена: {}. Освобождено около {megabytes} МБ.",
            done.join(", ")
        ),
        "partial" => format!(
            "Очистка выполнена частично. Удалено: {}. Не удалось: {}.",
            done.join(", "),
            failed.join(", ")
        ),
        _ => format!("Очистка не удалась: {}.", failed.join(", ")),
    }
}

pub(crate) async fn alert(state: &AppState, result: &CleanupResult) {
    let level = if result.outcome == "ok" {
        AlertLevel::Info
    } else {
        AlertLevel::Warning
    };
    let steps: Vec<Value> = result.steps.iter().map(step_json).collect();
    let raised = state
        .bus
        .alert(
            level,
            ALERT_CODE,
            summary(result),
            json!({ "steps": steps }),
        )
        .await;
    if let Err(error) = raised {
        tracing::warn!(%error, "could not raise the cleanup alert");
    }
}

pub(crate) fn outcome_of(steps: &[CleanupStepResult]) -> &'static str {
    let failed = steps.iter().filter(|step| step.outcome == "failed").count();
    if failed == 0 {
        "ok"
    } else if failed == steps.len() {
        "failed"
    } else {
        "partial"
    }
}

#[cfg(test)]
mod tests;

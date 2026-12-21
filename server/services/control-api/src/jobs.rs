//! Running a scheduled job: publishing its event, or doing the work here (the backup).

use jiff::Timestamp;
use serde_json::Value;
use server_common::CommonError;
use server_common::api::ReportKind;
use server_common::events::{AlertLevel, DigestBuildJob, Envelope, PeriodJob};
use server_common::logging::{note, observe, trace_id};
use server_common::process;
use server_common::subjects;
use server_common::time::days_before;

use crate::backup::{self, BackupError, check};
use crate::effective;
use crate::markdown_export;
use crate::pruning;
use crate::reports::{self, ReportError};
use crate::schedules::{self, ScheduleRow};
use crate::secret_watch;
use crate::state::AppState;

const PERIOD_SUBJECTS: [&str; 5] = [
    subjects::JOB_RECONCILE,
    subjects::JOB_ROLLUPS,
    subjects::JOB_HOT,
    subjects::JOB_TOPICS,
    subjects::JOB_GOLDEN,
];

#[derive(Debug, thiserror::Error)]
pub(crate) enum JobError {
    #[error("{0}")]
    Config(String),
    #[error("bus: {0}")]
    Bus(#[from] CommonError),
    #[error("backup: {0}")]
    Backup(#[from] BackupError),
    #[error("the restore check failed: {0}")]
    Check(String),
    #[error("database: {0}")]
    Db(#[from] server_db::DbError),
    #[error("report: {0}")]
    Report(#[from] ReportError),
}

/// Starts the job in the background and records its outcome in `schedules.last_result`.
pub(crate) fn spawn(state: &AppState, row: ScheduleRow, event_id: String, requested_by: String) {
    let state = state.clone();
    let tracker = state.tasks.clone();
    let trace = trace_id::current_or_new();
    tracker.spawn(trace_id::scope(trace, async move {
        let work = execute(&state, &row, event_id, &requested_by);
        let outcome = observed(&row.name, &requested_by, work).await;
        let text = match outcome {
            Ok(text) => text,
            Err(error) => {
                tracing::warn!(job = %row.name, %error, "a job failed");
                if row.name == schedules::BACKUP_JOB {
                    raise_backup_alert(&state, &error.to_string()).await;
                }
                format!("failed: {error}")
            }
        };
        if let Err(error) = schedules::finish(&state.pool, &row.name, Timestamp::now(), &text).await
        {
            tracing::warn!(job = %row.name, %error, "could not record a job's outcome");
        }
    }));
}

async fn observed<F>(name: &str, requested_by: &str, work: F) -> Result<String, JobError>
where
    F: std::future::Future<Output = Result<String, JobError>>,
{
    let span = process!("control.job", job = name, requested_by);
    observe(span, work).await
}

async fn raise_backup_alert(state: &AppState, reason: &str) {
    let raised = state
        .bus
        .alert(
            AlertLevel::Warning,
            "backup_failed",
            format!("Не удалось сделать резервную копию Postgres: {reason}"),
            serde_json::json!({ "job": schedules::BACKUP_JOB, "reason": reason }),
        )
        .await;
    if let Err(error) = raised {
        tracing::warn!(%error, "could not raise the backup alert");
    }
}

async fn execute(
    state: &AppState,
    row: &ScheduleRow,
    event_id: String,
    requested_by: &str,
) -> Result<String, JobError> {
    let kind = row
        .payload
        .get("kind")
        .and_then(Value::as_str)
        .unwrap_or_default();
    match kind {
        "period" => {
            let subject = row
                .payload
                .get("subject")
                .and_then(Value::as_str)
                .filter(|subject| PERIOD_SUBJECTS.contains(subject))
                .ok_or_else(|| {
                    JobError::Config(format!("job `{}` names no known subject", row.name))
                })?;
            let job = PeriodJob {
                from: None,
                to: None,
                requested_by: requested_by.to_string(),
            };
            publish(state, subject, event_id, job).await?;
            note("kind", "period");
            note("subject", subject);
            Ok(format!("published {subject}"))
        }
        "backup" => {
            note("kind", "backup");
            let result = backup::run(state).await?;
            if result.logs.outcome == "failed" {
                let reason = result.logs.reason.clone().unwrap_or_default();
                raise_backup_alert(state, &format!("the log archive failed: {reason}")).await;
            }
            // The nightly maintenance slot also forgets dedup marks no stream can redeliver.
            let pruned = match server_db::dedup::prune(&state.pool).await {
                Ok(count) => count,
                Err(error) => {
                    tracing::warn!(%error, "could not prune event_dedup");
                    0
                }
            };
            note("pruned", pruned);
            Ok(format!(
                "backup written, {} volumes, {} bytes; logs {}; {pruned} dedup marks pruned",
                result.volumes.len(),
                result.bytes,
                result.logs.outcome
            ))
        }
        "secrets_check" => {
            note("kind", "secrets_check");
            Ok(secret_watch::run(state).await?)
        }
        "markdown_export" => {
            note("kind", "markdown_export");
            let result = markdown_export::run(state).await?;
            Ok(markdown_export::summary(&result))
        }
        "retention" => {
            note("kind", "retention");
            Ok(pruning::run(state).await?)
        }
        "backup_check" => {
            note("kind", "backup_check");
            let result = check::run(state, None).await?;
            if result.ok {
                Ok(format!(
                    "backup {} restored: {} tables, {} rows",
                    result.id, result.tables, result.rows
                ))
            } else {
                Err(JobError::Check(result.failures.join("; ")))
            }
        }
        "report" => {
            let kind = row
                .payload
                .get("report")
                .and_then(Value::as_str)
                .and_then(ReportKind::parse)
                .ok_or_else(|| {
                    JobError::Config(format!("job `{}` names no known report", row.name))
                })?;
            note("kind", kind.as_str());
            Ok(reports::run_scheduled(state, kind).await?)
        }
        "digest" => {
            let job = digest_job(state, &row.payload, requested_by).await?;
            publish(state, subjects::JOB_DIGEST_BUILD, event_id, job).await?;
            note("kind", "digest");
            Ok("digest build requested".to_string())
        }
        other => Err(JobError::Config(format!(
            "job `{}` has an unknown kind `{other}`",
            row.name
        ))),
    }
}

async fn publish<T: serde::Serialize>(
    state: &AppState,
    subject: &str,
    event_id: String,
    payload: T,
) -> Result<(), JobError> {
    let envelope = Envelope::with_id(event_id, subject, state.bus.source(), payload);
    state.bus.publish(subject, &envelope).await?;
    Ok(())
}

async fn digest_job(
    state: &AppState,
    payload: &Value,
    requested_by: &str,
) -> Result<DigestBuildJob, JobError> {
    let days = payload
        .get("period_days")
        .and_then(Value::as_i64)
        .unwrap_or(7)
        .clamp(1, 366);
    let configured = payload
        .get("target")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .trim();
    let target = if configured.is_empty() {
        effective::load(state).await?.default_target
    } else {
        configured.to_string()
    };
    if target.trim().is_empty() {
        return Err(JobError::Config(
            "no digest target is configured (digest.default_target)".to_string(),
        ));
    }
    let chat_tags = payload
        .get("chat_tags")
        .and_then(Value::as_array)
        .map(|tags| {
            tags.iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    let period_to = Timestamp::now();
    Ok(DigestBuildJob {
        period_from: days_before(period_to, days, &state.zone),
        period_to,
        target,
        chat_tags,
        chat_ids: Vec::new(),
        style: None,
        requested_by: requested_by.to_string(),
        schedule: payload
            .get("schedule")
            .and_then(Value::as_str)
            .map(str::to_string),
    })
}

pub(crate) fn scheduled_event_id(name: &str, scheduled_for: Timestamp) -> String {
    format!("sched:{name}:{}", scheduled_for.as_second())
}

#[cfg(test)]
mod tests;

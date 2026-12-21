//! The morning report (Q73 item 1): the state of the system in one look, from what `/v1/status`,
//! the queues, the spend log and the disk watch already compute, with one verdict and the
//! reasons for it as fixed codes.

use axum::extract::State;
use jiff::{SignedDuration, Timestamp};
use server_common::api::{
    BackupFigure, ChainState, CollectedFigure, FailureFigure, Finding, MorningReport, NameCount,
    NextJob, QueueDepth, RestoreFigure, ServiceHealth, SpendingStatus, StatusReport, UsageRow,
    Verdict, reason,
};
use server_common::config::StorageConfig;
use server_common::logging::note;
use server_db::PgPool;

use super::figures::label_value;
use super::store;
use super::volumes;
use super::{ReportError, utc_day};
use crate::backup;
use crate::routes::{status, usage};
use crate::schedules::{self, BACKUP_CHECK_JOB, BACKUP_JOB, ScheduleRow};
use crate::spending;
use crate::state::AppState;

const BACKUP_OLD_AFTER_H: i64 = 36;
const RESTORE_CHECK_OLD_AFTER_D: i64 = 40;
const QUEUE_BACKLOG_AT: u64 = 2000;
const PROCESS_FAILURES_AT: i64 = 5;
const MODEL_FAILURE_MIN_REQUESTS: i64 = 5;
const MODEL_FAILURE_PERCENT: f64 = 20.0;
const NEXT_JOBS: usize = 5;
const FREQUENT_JOBS: [&str; 3] = ["reconcile", "rollups", "hot"];
const TOP_PROCESSES: usize = 8;

pub(crate) async fn build(state: &AppState) -> Result<MorningReport, ReportError> {
    let now = Timestamp::now();
    let day_ago = now
        .checked_sub(SignedDuration::from_hours(24))
        .map_err(|error| ReportError::Source(error.to_string()))?;
    let status = status::get_status(State(state.clone()))
        .await
        .map_err(|failure| ReportError::Source(format!("status: {failure}")))?
        .0;
    let (volumes, schedule_rows, collected, models) = tokio::join!(
        volumes::measure(&state.env.paths),
        schedules::all(&state.pool),
        collected_since(&state.pool, day_ago),
        usage::usage_between(state, day_ago, now),
    );
    let schedule_rows = schedule_rows?;
    let (models_known, models) = match models {
        Ok(report) => (true, report.rows),
        Err(failure) => {
            tracing::warn!(%failure, "the morning report has no model figures");
            (false, Vec::new())
        }
    };
    let failures = failures(state, &status, now).await?;
    let spending = match spending::report(state).await {
        Ok(report) => Some(report),
        Err(error) => {
            tracing::warn!(%error, "the morning report has no spending figures");
            None
        }
    };
    let mut report = MorningReport {
        at: now,
        verdict: Verdict::Fine,
        reasons: Vec::new(),
        services: status.services,
        volumes: volumes.iter().map(volumes::Volume::figure).collect(),
        backup: backup_figure(state, &schedule_rows).await,
        restore_check: restore_figure(&schedule_rows),
        failures,
        queues: busy(status.queues),
        collected: collected?,
        models_known,
        models,
        spending,
        next_jobs: next_jobs(&schedule_rows),
    };
    let collector_running = status
        .collector
        .as_ref()
        .is_some_and(|collector| collector.run_state == "running");
    report.reasons = judge(&report, &state.config.storage, collector_running);
    report.reasons.extend(offline_parts(state).await);
    report.verdict = verdict_of(&report.reasons);
    note("reasons", report.reasons.len());
    Ok(report)
}

/// A part that was online and is not (its disk was pulled out): one line each, naming it.
async fn offline_parts(state: &AppState) -> Vec<Finding> {
    match crate::storage::overview(state).await {
        Ok(overview) => overview
            .parts
            .iter()
            .filter(|part| !part.online && part.offline_since.is_some())
            .map(|part| Finding::new(reason::PART_OFFLINE, Some(&part.number.to_string()), None))
            .collect(),
        Err(error) => {
            tracing::warn!(%error, "the morning report has no storage parts");
            Vec::new()
        }
    }
}

pub(crate) fn verdict_of(reasons: &[Finding]) -> Verdict {
    if reasons.is_empty() {
        Verdict::Fine
    } else {
        Verdict::Look
    }
}

fn busy(queues: Vec<QueueDepth>) -> Vec<QueueDepth> {
    queues
        .into_iter()
        .filter(|queue| queue.pending > 0 || queue.ack_pending > 0)
        .collect()
}

async fn collected_since(pool: &PgPool, since: Timestamp) -> Result<CollectedFigure, ReportError> {
    let (messages, chats): (i64, i64) = sqlx::query_as(
        "SELECT count(*)::bigint, count(DISTINCT chat_id)::bigint FROM messages WHERE date >= $1",
    )
    .bind(server_db::to_db(since))
    .fetch_one(pool)
    .await?;
    Ok(CollectedFigure { messages, chats })
}

async fn failures(
    state: &AppState,
    status: &StatusReport,
    now: Timestamp,
) -> Result<FailureFigure, ReportError> {
    let yesterday = now
        .checked_sub(SignedDuration::from_hours(24))
        .map_err(|error| ReportError::Source(error.to_string()))?;
    let rows = store::load_figures(&state.pool, &utc_day(yesterday), &utc_day(now)).await?;
    let mut alerts: std::collections::BTreeMap<String, i64> = std::collections::BTreeMap::new();
    let mut processes: std::collections::BTreeMap<String, i64> = std::collections::BTreeMap::new();
    for row in rows {
        if row.process == "control.alert"
            && let Some(code) = label_value(&row.label, "alert")
        {
            *alerts.entry(code.to_string()).or_default() += row.count;
        }
        if row.outcome == "failed" {
            *processes.entry(row.process.clone()).or_default() += row.count;
        }
    }
    Ok(FailureFigure {
        failed_jobs: status.failed_jobs_24h,
        alerts: ranked(alerts, usize::MAX),
        processes: ranked(processes, TOP_PROCESSES),
    })
}

fn ranked(counts: std::collections::BTreeMap<String, i64>, keep: usize) -> Vec<NameCount> {
    let mut list: Vec<NameCount> = counts
        .into_iter()
        .map(|(name, count)| NameCount { name, count })
        .collect();
    list.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.name.cmp(&b.name)));
    list.truncate(keep);
    list
}

async fn backup_figure(state: &AppState, rows: &[ScheduleRow]) -> BackupFigure {
    let job = rows.iter().find(|row| row.name == BACKUP_JOB);
    let listed = backup::list(state).await.unwrap_or_else(|error| {
        tracing::warn!(%error, "the morning report could not list the backups");
        Default::default()
    });
    let newest = listed
        .postgres
        .iter()
        .max_by_key(|summary| summary.finished_at);
    BackupFigure {
        last_at: newest
            .map(|summary| summary.finished_at)
            .or_else(|| job.and_then(ScheduleRow::last)),
        last_bytes: newest.map(|summary| summary.bytes),
        last_result: job
            .and_then(|row| row.last_result.as_deref())
            .map(|result| result_word(result).to_string()),
        kept: listed.postgres.len(),
    }
}

fn restore_figure(rows: &[ScheduleRow]) -> RestoreFigure {
    let job = rows.iter().find(|row| row.name == BACKUP_CHECK_JOB);
    RestoreFigure {
        last_at: job.and_then(ScheduleRow::last),
        ok: job
            .filter(|row| row.last().is_some())
            .and_then(|row| row.last_result.as_deref())
            .map(|result| result_word(result) == "ok"),
    }
}

/// `failed: …` is what a job records when it failed; anything else is a success text.
fn result_word(result: &str) -> &'static str {
    if result.starts_with("failed") {
        "failed"
    } else {
        "ok"
    }
}

fn next_jobs(rows: &[ScheduleRow]) -> Vec<NextJob> {
    let mut jobs: Vec<NextJob> = rows
        .iter()
        .filter(|row| row.enabled && !FREQUENT_JOBS.contains(&row.name.as_str()))
        .filter_map(|row| {
            row.next().map(|at| NextJob {
                name: row.name.clone(),
                at,
            })
        })
        .collect();
    jobs.sort_by_key(|job| job.at);
    jobs.truncate(NEXT_JOBS);
    jobs
}

fn hours_since(now: Timestamp, at: Timestamp) -> f64 {
    (now.as_second() - at.as_second()) as f64 / 3600.0
}

/// The reasons the owner should look: fixed codes with the number that triggered each.
pub(crate) fn judge(
    report: &MorningReport,
    storage: &StorageConfig,
    collector_running: bool,
) -> Vec<Finding> {
    let mut found = Vec::new();
    for service in down_services(&report.services) {
        found.push(Finding::new(reason::SERVICE_DOWN, Some(service), None));
    }
    for volume in &report.volumes {
        let level = if volume.free_percent < storage.critical_free_percent {
            Some(reason::DISK_CRITICAL)
        } else if volume.free_percent < storage.warn_free_percent {
            Some(reason::DISK_LOW)
        } else {
            None
        };
        if let Some(code) = level {
            found.push(Finding::new(
                code,
                Some(volume.volume.as_str()),
                Some(volume.free_percent),
            ));
        }
    }
    judge_backups(report, &mut found);
    if report.failures.failed_jobs > 0 {
        found.push(Finding::new(
            reason::JOBS_FAILED,
            None,
            Some(report.failures.failed_jobs as f64),
        ));
    }
    for process in &report.failures.processes {
        if process.count >= PROCESS_FAILURES_AT {
            found.push(Finding::new(
                reason::PROCESSES_FAILING,
                Some(process.name.as_str()),
                Some(process.count as f64),
            ));
        }
    }
    for queue in &report.queues {
        if queue.pending >= QUEUE_BACKLOG_AT {
            found.push(Finding::new(
                reason::QUEUE_BACKLOG,
                Some(queue.consumer.as_str()),
                Some(queue.pending as f64),
            ));
        }
    }
    for row in &report.models {
        if row.requests >= MODEL_FAILURE_MIN_REQUESTS
            && failure_percent(row) >= MODEL_FAILURE_PERCENT
        {
            found.push(Finding::new(
                reason::MODEL_FAILURES,
                Some(row.model_group.as_str()),
                Some(failure_percent(row)),
            ));
        }
    }
    judge_spending(report, &mut found);
    if collector_running && report.collected.messages == 0 {
        found.push(Finding::new(reason::COLLECTION_STOPPED, None, None));
    }
    found
}

fn judge_spending(report: &MorningReport, found: &mut Vec<Finding>) {
    let Some(spending) = &report.spending else {
        return;
    };
    for alias in &spending.aliases {
        let code = match alias.status {
            SpendingStatus::LimitReached => reason::SPENDING_LIMIT,
            SpendingStatus::Warning => reason::SPENDING_WARN,
            _ => continue,
        };
        found.push(Finding::new(
            code,
            Some(alias.alias.as_str()),
            alias.percent,
        ));
    }
    for chain in &spending.chains {
        if chain.state != ChainState::Ok {
            found.push(Finding::new(
                reason::MODELS_EXHAUSTED,
                Some(chain.alias.as_str()),
                None,
            ));
        }
    }
}

fn failure_percent(row: &UsageRow) -> f64 {
    if row.requests <= 0 {
        return 0.0;
    }
    row.failures as f64 * 100.0 / row.requests as f64
}

fn down_services(services: &[ServiceHealth]) -> impl Iterator<Item = &str> {
    services
        .iter()
        .filter(|service| service.state == "down")
        .map(|service| service.service.as_str())
}

fn judge_backups(report: &MorningReport, found: &mut Vec<Finding>) {
    let now = report.at;
    match report.backup.last_at {
        None => found.push(Finding::new(reason::BACKUP_MISSING, None, None)),
        Some(at) => {
            let age = hours_since(now, at);
            if age > BACKUP_OLD_AFTER_H as f64 {
                found.push(Finding::new(reason::BACKUP_OLD, None, Some(age.round())));
            }
        }
    }
    if report.backup.last_result.as_deref() == Some("failed") {
        found.push(Finding::new(reason::BACKUP_FAILED, None, None));
    }
    if report.restore_check.ok == Some(false) {
        found.push(Finding::new(reason::RESTORE_CHECK_FAILED, None, None));
    }
    if let Some(at) = report.restore_check.last_at {
        let days = hours_since(now, at) / 24.0;
        if days > RESTORE_CHECK_OLD_AFTER_D as f64 {
            found.push(Finding::new(
                reason::RESTORE_CHECK_OLD,
                None,
                Some(days.round()),
            ));
        }
    }
}

#[cfg(test)]
mod tests;

//! The wake-up procedure (spec F-SCH-3, F-SCH-4): after a gap the system was not running,
//! apply each schedule's misfire policy to the runs it missed, record the gap, and tell the
//! owner in one message.

use std::time::Duration;

use jiff::Timestamp;
use serde_json::Value;
use server_common::api::{MissedJob, WakeSummary};
use server_common::ctl::CollectorStatus;
use server_common::events::AlertLevel;
use server_common::heartbeat::DOWN_AFTER;
use server_common::logging::{note, observe};
use server_common::process;
use server_db::to_db;

use crate::jobs;
use crate::schedules::{self, Misfire};
use crate::state::AppState;

const COLLECTOR_WAIT: Duration = Duration::from_secs(60);
const POLL: Duration = Duration::from_secs(1);
const MISSED_COUNT_CAP: usize = 1000;
const RUN_ALL_CAP: usize = 24;

pub(crate) async fn handle(state: &AppState, down_since: Timestamp) {
    let woke_at = Timestamp::now();
    let downtime_s = (woke_at.as_second() - down_since.as_second()).max(0);
    let span = process!("control.wake", downtime_s);
    if let Err(error) = observe(span, wake(state, down_since, woke_at, downtime_s)).await {
        tracing::error!(%error, "could not record the wake event");
    }
}

async fn wake(
    state: &AppState,
    down_since: Timestamp,
    woke_at: Timestamp,
    downtime_s: i64,
) -> Result<(), sqlx::Error> {
    let quiet = i64::try_from(DOWN_AFTER.as_secs()).unwrap_or(180) + 60;
    state.quiet_for(quiet);

    let chats = wait_for_collector(state, woke_at).await;
    let now = Timestamp::now();
    let missed_jobs = apply_misfire(state, down_since, now).await;
    note("chats_catching_up", chats.unwrap_or(0));
    note("missed_jobs", missed_jobs.len());
    let summary = WakeSummary {
        at: now,
        down_since,
        downtime_s,
        chats_catching_up: chats.unwrap_or(0),
        missed_jobs,
    };
    let details = serde_json::to_value(&summary).unwrap_or(Value::Null);

    let stored = sqlx::query(
        "INSERT INTO wake_events (down_since, downtime_s, summary) VALUES ($1, $2, $3)",
    )
    .bind(to_db(down_since))
    .bind(downtime_s)
    .bind(&details)
    .execute(&state.pool)
    .await;

    let message = message(&summary, chats);
    if let Err(error) = state
        .bus
        .alert(AlertLevel::Info, "wake", message, details)
        .await
    {
        tracing::warn!(%error, "could not raise the wake alert");
    }
    stored.map(|_| ())
}

/// The number of chats still catching up, once the collector has said something new; `None`
/// when it stays silent for a minute.
async fn wait_for_collector(state: &AppState, woke_at: Timestamp) -> Option<usize> {
    let deadline = tokio::time::Instant::now() + COLLECTOR_WAIT;
    loop {
        if let Some(cached) = crate::collector::snapshot(state).await
            && cached.seen_at >= woke_at
        {
            return Some(catching_up(&cached.status));
        }
        if tokio::time::Instant::now() >= deadline {
            return None;
        }
        tokio::select! {
            () = state.cancel.cancelled() => return None,
            () = tokio::time::sleep(POLL) => {}
        }
    }
}

fn catching_up(status: &CollectorStatus) -> usize {
    status
        .chats
        .iter()
        .filter(|chat| matches!(chat.phase.as_str(), "catch_up" | "head_backfill"))
        .count()
}

async fn apply_misfire(state: &AppState, down_since: Timestamp, now: Timestamp) -> Vec<MissedJob> {
    let span = process!(debug, "control.wake_misfire");
    match observe(span, misfire(state, down_since, now)).await {
        Ok(report) => report,
        Err(error) => {
            tracing::error!(%error, "could not read the schedules after a wake-up");
            Vec::new()
        }
    }
}

async fn misfire(
    state: &AppState,
    down_since: Timestamp,
    now: Timestamp,
) -> Result<Vec<MissedJob>, server_db::DbError> {
    let rows = schedules::all(&state.pool).await?;
    let mut report = Vec::new();
    for row in rows.into_iter().filter(|row| row.enabled) {
        let Some(cron) = row.cron() else {
            continue;
        };
        let zone = row.zone(&state.zone);
        let missed = cron.occurrences(down_since, now, &zone, MISSED_COUNT_CAP);
        if missed.is_empty() {
            continue;
        }
        let policy = row.misfire();
        let decision = decide(policy, &missed, now, row.max_catchup());
        for occurrence in &decision.runs {
            start(state, &row, *occurrence);
        }
        let action = decision.action;
        if let Err(error) =
            schedules::set_next(&state.pool, &row.name, cron.next_after(now, &zone)).await
        {
            tracing::error!(job = %row.name, %error, "could not move a schedule on after a wake-up");
        }
        if action != "ran"
            && let Err(error) =
                schedules::note_result(&state.pool, &row.name, &format!("{action} after downtime"))
                    .await
        {
            tracing::warn!(job = %row.name, %error, "could not note a skipped run");
        }
        report.push(MissedJob {
            name: row.name.clone(),
            missed_runs: u32::try_from(missed.len()).unwrap_or(u32::MAX),
            misfire: policy.as_str().to_string(),
            action: action.to_string(),
        });
    }
    note("missed_jobs", report.len());
    Ok(report)
}

/// What to do about the runs a schedule missed while the system was down.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Decision {
    pub(crate) action: &'static str,
    pub(crate) runs: Vec<Timestamp>,
}

/// Applies a misfire policy to the occurrences in `missed` (oldest first, never empty).
pub(crate) fn decide(
    policy: Misfire,
    missed: &[Timestamp],
    now: Timestamp,
    max_catchup: Option<Duration>,
) -> Decision {
    let Some(latest) = missed.last().copied() else {
        return Decision {
            action: "skipped",
            runs: Vec::new(),
        };
    };
    match policy {
        Misfire::Skip => Decision {
            action: "skipped",
            runs: Vec::new(),
        },
        Misfire::RunOnce => {
            let age = u64::try_from(now.as_second() - latest.as_second()).unwrap_or(0);
            if max_catchup.is_some_and(|limit| age > limit.as_secs()) {
                Decision {
                    action: "too_old",
                    runs: Vec::new(),
                }
            } else {
                Decision {
                    action: "ran",
                    runs: vec![latest],
                }
            }
        }
        Misfire::RunAll => {
            let from = missed.len().saturating_sub(RUN_ALL_CAP);
            Decision {
                action: "ran",
                runs: missed[from..].to_vec(),
            }
        }
    }
}

fn start(state: &AppState, row: &schedules::ScheduleRow, scheduled_for: Timestamp) {
    jobs::spawn(
        state,
        row.clone(),
        jobs::scheduled_event_id(&row.name, scheduled_for),
        "scheduler".to_string(),
    );
}

fn message(summary: &WakeSummary, chats: Option<usize>) -> String {
    let mut text = format!("Сервер проснулся после {}", duration_ru(summary.downtime_s));
    match chats {
        Some(0) => text.push_str(", все чаты уже актуальны"),
        Some(count) => text.push_str(&format!(
            ", догоняю {count} {}",
            plural(count, "чат", "чата", "чатов")
        )),
        None => text.push_str(", сборщик пока не отвечает"),
    }
    if !summary.missed_jobs.is_empty() {
        let jobs: Vec<String> = summary
            .missed_jobs
            .iter()
            .map(|job| format!("{} ({})", job_title(&job.name), action_ru(&job.action)))
            .collect();
        text.push_str(&format!(". Пропущенные задачи: {}", jobs.join(", ")));
    }
    text
}

fn duration_ru(seconds: i64) -> String {
    let seconds = seconds.max(0);
    let days = seconds / 86_400;
    let hours = (seconds % 86_400) / 3600;
    let minutes = (seconds % 3600) / 60;
    match (days, hours, minutes) {
        (0, 0, 0) => "менее минуты".to_string(),
        (0, 0, m) => format!("{m} мин"),
        (0, h, m) => format!("{h} ч {m} мин"),
        (d, h, _) => format!("{d} д {h} ч"),
    }
}

fn plural(count: usize, one: &'static str, few: &'static str, many: &'static str) -> &'static str {
    let tens = count % 100;
    let units = count % 10;
    if (11..=14).contains(&tens) {
        many
    } else {
        match units {
            1 => one,
            2..=4 => few,
            _ => many,
        }
    }
}

pub(crate) fn job_title(name: &str) -> String {
    match name {
        "reconcile" => "сверка архива и индекса".to_string(),
        "rollups" => "свёртки статистики".to_string(),
        "hot" => "горячие темы".to_string(),
        "topics" => "кластеры тем".to_string(),
        "backup" => "бэкап Postgres".to_string(),
        "backup_check" => "проверка восстановления бэкапа".to_string(),
        "secrets_check" => "проверка секретов".to_string(),
        "markdown_export" => "выгрузка заметок в Obsidian".to_string(),
        "retention" => "очистка по срокам хранения".to_string(),
        "golden" => "золотой набор вопросов".to_string(),
        other => match other.strip_prefix(schedules::DIGEST_PREFIX) {
            Some(digest) => format!("дайджест «{digest}»"),
            None => other.to_string(),
        },
    }
}

fn action_ru(action: &str) -> &'static str {
    match action {
        "ran" => "запущена",
        "skipped" => "пропущена",
        _ => "слишком давно, не запускалась",
    }
}

#[cfg(test)]
mod tests;

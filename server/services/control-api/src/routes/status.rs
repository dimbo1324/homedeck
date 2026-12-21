use axum::Json;
use axum::extract::State;
use jiff::Timestamp;
use server_common::api::{GpuState, ServiceHealth, StatusReport, WakeSummary};
use server_common::heartbeat::DOWN_AFTER;
use server_common::subjects;
use server_common::time::in_daily_window;
use server_db::{failed_jobs, heartbeat};

use crate::collector;
use crate::diskinfo;
use crate::failure::{ApiFailure, ApiResult};
use crate::monitor::EXPECTED_SERVICES;
use crate::queues;
use crate::state::AppState;

const LATE_AFTER_S: i64 = 60;

pub(crate) async fn get_status(State(state): State<AppState>) -> ApiResult<StatusReport> {
    let now = Timestamp::now();
    let (services, snapshot, queue_depths, disk, holder, last_wake, failed) = tokio::join!(
        services(&state, now),
        collector::snapshot(&state),
        queues::depths(&state.bus, &queues::ALL),
        diskinfo::usage(archive_dir(&state)),
        gpu_holder(&state),
        last_wake(&state),
        failed_jobs::count_since(&state.pool, 24),
    );
    let window = state.config.gpu.night_window.clone();
    Ok(Json(StatusReport {
        at: now,
        version: server_common::version::VERSION.to_string(),
        uptime_s: i64::try_from(state.started.elapsed().as_secs()).unwrap_or(i64::MAX),
        services: services?,
        collector_seen_at: snapshot.as_ref().map(|cached| cached.seen_at),
        collector: snapshot.map(|cached| cached.status),
        queues: queue_depths,
        disk,
        gpu: GpuState {
            holder,
            in_night_window: in_daily_window(now, &window, &state.zone),
            night_window: window,
        },
        last_wake: last_wake?,
        failed_jobs_24h: failed?,
    }))
}

/// The archive folder the system writes to now; the data folder's when the registry cannot be
/// read, since this is only a measurement.
fn archive_dir(state: &AppState) -> std::path::PathBuf {
    match crate::storage::roots::load(&state.env.paths) {
        Ok(storage) => storage.active_dir(server_common::storage::Kind::Archive),
        Err(error) => {
            tracing::warn!(%error, "the storage registry cannot be read for the disk figure");
            state.env.paths.archive.clone()
        }
    }
}

async fn services(state: &AppState, now: Timestamp) -> Result<Vec<ServiceHealth>, ApiFailure> {
    let beats = heartbeat::all(&state.pool).await?;
    let mut report: Vec<ServiceHealth> = EXPECTED_SERVICES
        .iter()
        .map(|name| ServiceHealth {
            service: (*name).to_string(),
            last_heartbeat: None,
            state: "unknown".to_string(),
        })
        .collect();
    for beat in beats {
        let age = (now.as_second() - beat.at.as_second()).max(0);
        let health = ServiceHealth {
            service: beat.service.clone(),
            last_heartbeat: Some(beat.at),
            state: classify(age).to_string(),
        };
        match report
            .iter_mut()
            .find(|entry| entry.service == beat.service)
        {
            Some(entry) => *entry = health,
            None => report.push(health),
        }
    }
    Ok(report)
}

fn classify(age_s: i64) -> &'static str {
    if age_s < LATE_AFTER_S {
        "up"
    } else if u64::try_from(age_s).is_ok_and(|age| age <= DOWN_AFTER.as_secs()) {
        "late"
    } else {
        "down"
    }
}

async fn gpu_holder(state: &AppState) -> Option<String> {
    let store = state
        .bus
        .jetstream()
        .get_key_value(subjects::LOCKS_BUCKET)
        .await
        .ok()?;
    let value = store.get(subjects::GPU_LOCK_KEY).await.ok().flatten()?;
    Some(String::from_utf8_lossy(&value).into_owned())
}

async fn last_wake(state: &AppState) -> Result<Option<WakeSummary>, ApiFailure> {
    let row: Option<(serde_json::Value,)> =
        sqlx::query_as("SELECT summary FROM wake_events ORDER BY at DESC LIMIT 1")
            .fetch_optional(&state.pool)
            .await?;
    Ok(row.and_then(|(summary,)| serde_json::from_value(summary).ok()))
}

#[cfg(test)]
mod tests;

//! The disk watch (Q72 item 4): every ten minutes, each volume behind the data folders is
//! compared with `[storage]`, and the owner is told through the bot when one runs short.
//!
//! The collector has a guard of its own on the archive disk (`disk_high`); while it reports
//! the disk below its low watermark this watch stays silent about that volume, so one disk is
//! never announced twice. What takes the space comes from the day's samples: the folders are
//! walked once a day, never on every check.

use std::collections::BTreeMap;
use std::time::Duration;

use jiff::Timestamp;
use jiff::tz::TimeZone;
use serde_json::json;
use server_common::api::ALERT_CODE_DISK_LOW;
use server_common::config::StorageConfig;
use server_common::events::AlertLevel;
use server_common::logging::{note, observe, skipped, trace_id};
use server_common::process;
use server_db::settings;

use self::decision::{Decision, Level, Memory, decide};
use self::sizes::Sizes;
use super::format::{bytes_ru, percent_ru};
use super::store;
use super::volumes::{self, Volume};
use crate::collector;
use crate::state::AppState;

pub(crate) mod decision;
pub(crate) mod sizes;

const EVERY: Duration = Duration::from_secs(600);
const STATE_KEY: &str = "disk_watch.state";
const COLLECTOR_FRESH_S: i64 = 30 * 60;

type Remembered = BTreeMap<String, Memory>;

pub(crate) async fn run(state: AppState) {
    let mut ticker = tokio::time::interval(EVERY);
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        tokio::select! {
            () = state.cancel.cancelled() => return,
            _ = ticker.tick() => {}
        }
        trace_id::scope(trace_id::current_or_new(), check(&state)).await;
    }
}

/// One pass of the watch.
pub(crate) async fn check(state: &AppState) {
    let span = process!("control.disk_watch");
    if let Err(error) = observe(span, look(state)).await {
        tracing::warn!(%error, "the disk watch could not finish a pass");
    }
}

fn today() -> String {
    Timestamp::now().to_zoned(TimeZone::UTC).date().to_string()
}

async fn look(state: &AppState) -> server_db::Result<()> {
    let volumes = volumes::measure(&state.env.paths).await;
    if volumes.is_empty() {
        skipped();
        return Ok(());
    }
    note("volumes", volumes.len());
    let day = today();
    for volume in &volumes {
        let free = i64::try_from(volume.free_bytes).unwrap_or(i64::MAX);
        let total = i64::try_from(volume.total_bytes).unwrap_or(i64::MAX);
        store::save_sample(&state.pool, &day, &format!("free:{}", volume.key), free).await?;
        store::save_sample(&state.pool, &day, &format!("total:{}", volume.key), total).await?;
    }
    let sized = ensure_sizes(state, &day).await?;
    let mut remembered = load_memory(state).await;
    let before = remembered.clone();
    let covered = collector_covers_archive(state).await;
    let now_s = Timestamp::now().as_second();
    let mut raised = 0_u32;
    for volume in &volumes {
        let free_percent = volume.free_percent();
        let memory = remembered.get(&volume.key).copied();
        match decide(&state.config.storage, free_percent, memory.as_ref(), now_s) {
            Decision::Silent => {}
            Decision::Clear => {
                remembered.remove(&volume.key);
            }
            Decision::Remember(level) => {
                let at = memory.map_or(now_s, |last| last.at);
                remembered.insert(
                    volume.key.clone(),
                    Memory {
                        level,
                        at,
                        free_percent,
                    },
                );
            }
            Decision::Raise(level) => {
                let covers = covered && volume.holds("archive");
                let said = !covers && raise(state, volume, level, &sized.sizes).await;
                if said || covers {
                    remembered.insert(
                        volume.key.clone(),
                        Memory {
                            level,
                            at: now_s,
                            free_percent,
                        },
                    );
                }
                if said {
                    raised += 1;
                }
            }
        }
    }
    if remembered != before {
        save_memory(state, &remembered).await;
    }
    note("raised", raised);
    note("walked", sized.walked);
    if raised == 0 && !sized.walked {
        skipped();
    }
    Ok(())
}

struct TodaysSizes {
    sizes: Sizes,
    walked: bool,
}

/// Today's sizes: those already sampled, or, for the first pass of the UTC day, measured now.
async fn ensure_sizes(state: &AppState, day: &str) -> server_db::Result<TodaysSizes> {
    if store::has_sample(&state.pool, day, sizes::ARCHIVE).await? {
        let rows = store::load_samples(&state.pool, day).await?;
        let today: Vec<_> = rows.into_iter().filter(|row| row.day == day).collect();
        return Ok(TodaysSizes {
            sizes: Sizes::from_samples(&today),
            walked: false,
        });
    }
    let mut measured = sizes::measure_folders(&state.env.paths, &state.cancel).await;
    measured.database = database_size(state).await;
    for (subject, value) in measured.subjects() {
        if let Some(bytes) = value {
            let bytes = i64::try_from(bytes).unwrap_or(i64::MAX);
            store::save_sample(&state.pool, day, subject, bytes).await?;
        }
    }
    Ok(TodaysSizes {
        sizes: measured,
        walked: true,
    })
}

async fn database_size(state: &AppState) -> Option<u64> {
    let row: Result<(i64,), sqlx::Error> =
        sqlx::query_as("SELECT pg_database_size(current_database())")
            .fetch_one(&state.pool)
            .await;
    match row {
        Ok((bytes,)) => u64::try_from(bytes).ok(),
        Err(error) => {
            tracing::warn!(%error, "could not read the database's size");
            None
        }
    }
}

/// Whether the collector's own guard says the archive disk is below its low watermark.
async fn collector_covers_archive(state: &AppState) -> bool {
    let Some(cached) = collector::snapshot(state).await else {
        return false;
    };
    let fresh = Timestamp::now().as_second() - cached.seen_at.as_second() < COLLECTOR_FRESH_S;
    fresh
        && cached
            .status
            .disk
            .is_some_and(|disk| disk.free_bytes < disk.low_bytes)
}

async fn load_memory(state: &AppState) -> Remembered {
    match settings::get::<Remembered>(&state.pool, STATE_KEY).await {
        Ok(found) => found.unwrap_or_default(),
        Err(error) => {
            tracing::warn!(%error, "could not read what the disk watch said before");
            Remembered::new()
        }
    }
}

async fn save_memory(state: &AppState, remembered: &Remembered) {
    if let Err(error) = settings::set(&state.pool, STATE_KEY, remembered).await {
        tracing::warn!(%error, "could not record what the disk watch said");
    }
}

/// Raises the alert; whether the bus took it.
async fn raise(state: &AppState, volume: &Volume, level: Level, sizes: &Sizes) -> bool {
    let (alert_level, text) = alert_for(
        &state.config.storage,
        volume,
        level,
        sizes,
        state.config.backups_kept(),
    );
    let details = json!({
        "subject": volume.key,
        "volume": volume.key,
        "roles": volume.roles,
        "free_percent": volume.free_percent(),
        "free_bytes": volume.free_bytes,
        "total_bytes": volume.total_bytes,
        "sizes": {
            "archive": sizes.archive,
            "backups": sizes.backups,
            "exports": sizes.exports,
        },
    });
    let span = process!("control.alert", alert = ALERT_CODE_DISK_LOW);
    let sent = observe(
        span,
        state
            .bus
            .alert(alert_level, ALERT_CODE_DISK_LOW, text, details),
    )
    .await;
    match sent {
        Ok(()) => true,
        Err(error) => {
            tracing::warn!(%error, "could not raise the disk alert");
            false
        }
    }
}

fn role_ru(role: &str) -> &str {
    match role {
        "archive" => "архив",
        "backups" => "резервные копии",
        "config" => "настройки",
        "exports" => "выгрузки",
        "models" => "модели",
        "session" => "сессия Telegram",
        other => other,
    }
}

/// The alert's level and its text for the owner: how much is left, what takes the space (only
/// of the folders on this volume) and what can be freed.
pub(crate) fn alert_for(
    config: &StorageConfig,
    volume: &Volume,
    level: Level,
    sizes: &Sizes,
    backups_kept: usize,
) -> (AlertLevel, String) {
    let (alert_level, title) = match level {
        Level::Warning => (AlertLevel::Warning, "Мало места на диске"),
        Level::Critical => (AlertLevel::Critical, "Почти нет места на диске"),
    };
    let held: Vec<&str> = volume.roles.iter().map(|role| role_ru(role)).collect();
    let mut text = format!(
        "{title}: свободно {} ({} из {}; порог {}). На нём: {}.",
        percent_ru(volume.free_percent()),
        bytes_ru(volume.free_bytes),
        bytes_ru(volume.total_bytes),
        percent_ru(match level {
            Level::Warning => config.warn_free_percent,
            Level::Critical => config.critical_free_percent,
        }),
        held.join(", "),
    );
    let mut takes: Vec<String> = Vec::new();
    for (role, size) in [
        ("archive", sizes.archive),
        ("backups", sizes.backups),
        ("exports", sizes.exports),
    ] {
        if let (true, Some(size)) = (volume.holds(role), size) {
            takes.push(format!("{} {}", role_ru(role), bytes_ru(size)));
        }
    }
    if takes.is_empty() {
        text.push_str(" Размеры папок ещё не измерены (измеряются раз в сутки).");
    } else {
        text.push_str(&format!(" Занимают: {}.", takes.join(", ")));
    }
    let mut freeable: Vec<String> = Vec::new();
    if volume.holds("backups") {
        freeable.push(format!(
            "старые резервные копии (хранится {backups_kept}, число задаёт retention.backups)"
        ));
    }
    if volume.holds("exports") {
        freeable.push("выгрузки".to_string());
    }
    if freeable.is_empty() {
        text.push_str(" Освободить здесь нечего: перенесите данные на другой диск.");
    } else {
        text.push_str(&format!(
            " Можно освободить: {}. Архив удаляется только вместе с данными.",
            freeable.join(", ")
        ));
    }
    (alert_level, text)
}

#[cfg(test)]
mod tests;

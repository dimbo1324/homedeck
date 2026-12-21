//! Keeping `storage_parts` current: at a switch, once a day, and a light look every few
//! minutes at which parts are online, so that a disk that went away is noticed the same hour
//! and one that came back is told as well.

use std::time::Duration;

use jiff::Timestamp;
use serde_json::json;
use server_common::api::ALERT_CODE_PART_OFFLINE;
use server_common::events::AlertLevel;
use server_common::logging::{note, observe, skipped, trace_id};
use server_common::process;
use server_common::storage::{Kind, Storage};

use super::error::StorageApiError;
use super::table::{self, Row};
use super::{kinds_of, load};
use crate::reports::disk_watch::sizes::dir_size;
use crate::state::AppState;

const LOOK_EVERY: Duration = Duration::from_secs(300);
const COUNT_EVERY: Duration = Duration::from_secs(24 * 3600);

/// What changed since the last look: the parts that were online and are not, and the other way
/// round.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Changes {
    pub(crate) went_offline: Vec<u32>,
    pub(crate) came_back: Vec<u32>,
}

/// The rows the registry implies, without counting anything: the registry's fields, the
/// online flag and `offline_since`, with the counts of `previous` kept.
pub(crate) fn rows_from(
    storage: &Storage,
    previous: &std::collections::HashMap<u32, Row>,
    now: Timestamp,
) -> (Vec<Row>, Changes) {
    let mut rows = Vec::new();
    let mut changes = Changes::default();
    for entry in &storage.registry().parts {
        let online = storage.is_online(entry.number);
        let before = previous.get(&entry.number);
        let was_online = before.is_some_and(|row| row.online);
        let mut row = before.cloned().unwrap_or(Row {
            number: entry.number,
            host_path: String::new(),
            attached: entry.attached,
            online,
            active_for: Vec::new(),
            opened_at: Some(entry.opened_at),
            chats: 0,
            messages: 0,
            bytes: 0,
            first_at: None,
            last_at: None,
            last_seen_at: None,
            offline_since: None,
        });
        row.host_path.clone_from(&entry.host_path);
        row.attached = entry.attached;
        row.online = online;
        row.active_for = kinds_of(storage, entry.number);
        row.opened_at = Some(entry.opened_at);
        if online {
            row.offline_since = None;
            if before.is_some() && !was_online {
                changes.came_back.push(entry.number);
            }
        } else {
            if was_online {
                row.offline_since = Some(now);
                changes.went_offline.push(entry.number);
            }
            if entry.attached && before.is_none() {
                row.offline_since = Some(now);
            }
        }
        rows.push(row);
    }
    (rows, changes)
}

/// One look. With `count`, the online parts are counted again (rows in the database, bytes on
/// disk), which walks the folders and is meant for once a day and for a switch.
pub(crate) async fn refresh(state: &AppState, count: bool) -> Result<Changes, StorageApiError> {
    let storage = load(state).await?;
    let previous = table::load(&state.pool).await?;
    let now = Timestamp::now();
    let (mut rows, changes) = rows_from(&storage, &previous, now);
    if count {
        for row in rows.iter_mut().filter(|row| row.online) {
            let (chats, messages, first, last) = table::held(&state.pool, row.number).await?;
            row.chats = chats;
            row.messages = messages;
            row.first_at = first;
            row.last_at = last;
            if let Some(dir) = storage.dir(row.number, Kind::Archive) {
                let cancel = state.cancel.clone();
                let bytes = tokio::task::spawn_blocking(move || dir_size(&dir, &cancel)).await?;
                row.bytes = bytes
                    .and_then(|bytes| i64::try_from(bytes).ok())
                    .unwrap_or(row.bytes);
            }
            row.last_seen_at = Some(now);
        }
    }
    for row in &rows {
        table::save(&state.pool, row).await?;
    }
    let numbers = rows
        .iter()
        .filter_map(|row| i32::try_from(row.number).ok())
        .collect();
    table::retain(&state.pool, numbers).await?;
    Ok(changes)
}

pub(crate) async fn refresh_logged(state: &AppState) {
    if let Err(error) = refresh(state, true).await {
        tracing::warn!(%error, "the storage parts could not be recorded");
    }
}

pub(crate) fn alert_text(number: u32, went_offline: bool) -> String {
    if went_offline {
        format!(
            "Диск части хранилища {number} недоступен. Поиск и ответы работают, но файлы этой части \
             (голосовые, картинки, старые копии) ждут возвращения диска."
        )
    } else {
        format!("Диск части хранилища {number} снова доступен.")
    }
}

async fn announce(state: &AppState, changes: &Changes) {
    for (numbers, offline) in [(&changes.went_offline, true), (&changes.came_back, false)] {
        for number in numbers {
            let level = if offline {
                AlertLevel::Warning
            } else {
                AlertLevel::Info
            };
            let raised = state
                .bus
                .alert(
                    level,
                    ALERT_CODE_PART_OFFLINE,
                    alert_text(*number, offline),
                    json!({ "part": number, "offline": offline }),
                )
                .await;
            if let Err(error) = raised {
                tracing::warn!(%error, "could not raise the storage part alert");
            }
        }
    }
}

pub(crate) async fn run(state: AppState) {
    let mut ticker = tokio::time::interval(LOOK_EVERY);
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut counted: Option<std::time::Instant> = None;
    loop {
        tokio::select! {
            () = state.cancel.cancelled() => return,
            _ = ticker.tick() => {}
        }
        let count = counted.is_none_or(|at| at.elapsed() >= COUNT_EVERY);
        let span = if count {
            process!("control.storage_watch")
        } else {
            process!(debug, "control.storage_watch")
        };
        let outcome = trace_id::scope(
            trace_id::current_or_new(),
            observe(span, async {
                let changes = refresh(&state, count).await?;
                note("went_offline", changes.went_offline.len());
                note("came_back", changes.came_back.len());
                if changes == Changes::default() && !count {
                    skipped();
                }
                Ok::<_, StorageApiError>(changes)
            }),
        )
        .await;
        match outcome {
            Ok(changes) => {
                if count {
                    counted = Some(std::time::Instant::now());
                }
                announce(&state, &changes).await;
            }
            Err(error) => tracing::warn!(%error, "the storage parts could not be looked at"),
        }
    }
}

#[cfg(test)]
mod tests;

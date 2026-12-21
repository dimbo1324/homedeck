//! Storage in parts, the control API's side (docs/storage-parts.md): the `storage_parts` table
//! beside the registry, `GET /v1/storage`, and the owner's two-step switch. The registry
//! (`config/storage.toml`) is the single source of truth; this module reads it at every call
//! and writes it only for backups and exports (the archive's entry is written by the collector).

use std::collections::BTreeSet;

use jiff::Timestamp;
use server_common::api::{StorageOverview, StoragePartView};
use server_common::storage::{Kind, Storage};
use tokio::sync::Mutex as AsyncMutex;

use crate::auth::Caller;
use crate::confirm::Confirmations;
use crate::state::AppState;

mod error;
#[cfg(test)]
mod fixtures;
pub(crate) mod roots;
mod switch;
mod table;
pub(crate) mod watch;

pub(crate) use error::StorageApiError;
pub(crate) use switch::{prepare, run};

/// What a confirmation of a switch stands for: the part and exactly the kinds that move.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SwitchPlan {
    pub(crate) number: u32,
    pub(crate) kinds: BTreeSet<Kind>,
}

/// What `AppState` holds: the confirmations, and the lock that lets one switch run at a time.
#[derive(Default)]
pub(crate) struct StorageGate {
    pub(crate) running: AsyncMutex<()>,
    tokens: Confirmations<SwitchPlan>,
}

pub(crate) fn require_owner(caller: &Caller) -> Result<(), StorageApiError> {
    crate::cleanup::require_owner(caller).map_err(|_| StorageApiError::NotOwner)
}

pub(crate) async fn load(state: &AppState) -> Result<Storage, StorageApiError> {
    let paths = state.env.paths.clone();
    Ok(tokio::task::spawn_blocking(move || roots::load(&paths)).await??)
}

pub(crate) fn kinds_of(storage: &Storage, number: u32) -> Vec<String> {
    Kind::ALL
        .into_iter()
        .filter(|kind| storage.active(*kind) == number)
        .map(|kind| kind.as_str().to_string())
        .collect()
}

/// The registry's parts with what was last counted for each. The registry's own fields
/// (attached, online, active for) are current; the counts say when they were taken.
pub(crate) async fn overview(state: &AppState) -> Result<StorageOverview, StorageApiError> {
    let storage = load(state).await?;
    let stored = table::load(&state.pool).await?;
    let parts = storage
        .registry()
        .parts
        .iter()
        .map(|entry| {
            let known = stored.get(&entry.number);
            StoragePartView {
                number: entry.number,
                host_path: entry.host_path.clone(),
                attached: entry.attached,
                online: storage.is_online(entry.number),
                active_for: kinds_of(&storage, entry.number),
                opened_at: Some(entry.opened_at),
                chats: known.map_or(0, |row| row.chats),
                messages: known.map_or(0, |row| row.messages),
                bytes: known.map_or(0, |row| row.bytes),
                first_at: known.and_then(|row| row.first_at),
                last_at: known.and_then(|row| row.last_at),
                last_seen_at: known.and_then(|row| row.last_seen_at),
                offline_since: known.and_then(|row| row.offline_since),
            }
        })
        .collect();
    Ok(StorageOverview {
        installation: storage.registry().installation.clone(),
        parts,
        busy: state.storage.running.try_lock().is_err()
            || state.backup_lock.try_lock().is_err()
            || state.check_lock.try_lock().is_err(),
    })
}

pub(crate) fn now() -> Timestamp {
    Timestamp::now()
}

#[cfg(test)]
mod tests;

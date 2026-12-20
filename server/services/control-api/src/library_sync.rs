//! Keeps `library_entries` in step with `chats.toml` and with what the collector resolved.
//!
//! The collector reports each library entry by `display_ref` (an invitation never carries its
//! hash), so entries are matched by that text, and by their order among entries sharing it.

use std::path::PathBuf;

use homedeck_chats::library::{ChatEntry, Library, load_library};
use homedeck_chats::refs::display_ref;
use server_common::ctl::{CollectorStatus, LibraryEntryWire};
use server_common::logging::{note, observe};
use server_common::process;
use server_db::chats::{self, NewLibraryEntry};

use crate::failure::ApiFailure;
use crate::state::AppState;

pub(crate) async fn load(path: PathBuf) -> Result<Library, String> {
    match tokio::task::spawn_blocking(move || load_library(&path)).await {
        Ok(Ok(library)) => Ok(library),
        Ok(Err(error)) => Err(error.to_string()),
        Err(error) => Err(error.to_string()),
    }
}

pub(crate) async fn load_current(state: &AppState) -> Result<Library, ApiFailure> {
    load(state.env.paths.chats_toml())
        .await
        .map_err(|message| ApiFailure::conflict(format!("chats.toml cannot be read: {message}")))
}

/// Gives every entry of `chats.toml` a row in `library_entries` (a hand-edited file may hold
/// entries that were never added through the API).
pub(crate) async fn ensure_rows(state: &AppState) -> Result<(), ApiFailure> {
    let library = load_current(state).await?;
    let existing = chats::library(&state.pool).await?;
    for entry in &library.entries {
        let key = chats::ref_key(&entry.reference);
        if existing.iter().any(|row| row.ref_key == key) {
            continue;
        }
        let new = NewLibraryEntry {
            reference: &entry.reference,
            name: entry.name.as_deref(),
            local_only: chats::is_invitation(&entry.reference),
            tags: &[],
            lang_hint: None,
            added_by: "system",
        };
        chats::insert_library_entry(&state.pool, &new).await?;
    }
    Ok(())
}

pub(crate) async fn on_status(state: &AppState, status: &CollectorStatus) {
    let fingerprint: Vec<_> = status
        .library
        .iter()
        .map(|entry| (entry.reference.clone(), entry.status.clone(), entry.chat_id))
        .collect();
    {
        let mut seen = state.library_seen.lock().await;
        if seen.as_ref() == Some(&fingerprint) {
            return;
        }
        *seen = Some(fingerprint);
    }
    let span = process!("control.library_sync", entries = status.library.len());
    if let Err(failure) = observe(span, apply(state, &status.library)).await {
        tracing::warn!(
            reason = %failure,
            "the library resolutions could not be stored; will retry"
        );
        *state.library_seen.lock().await = None;
    }
}

async fn apply(state: &AppState, wire: &[LibraryEntryWire]) -> Result<(), ApiFailure> {
    ensure_rows(state).await?;
    let library = load_current(state).await?;
    let pairs = pair(&library.entries, wire);
    note("resolved", pairs.len());
    for (entry, resolved) in pairs {
        let key = chats::ref_key(&entry.reference);
        chats::resolve_library_entry(&state.pool, &key, resolved.chat_id, &resolved.status).await?;
    }
    Ok(())
}

/// Pairs each entry with the collector's report of it: by `display_ref`, and by position
/// among the entries that share one.
fn pair<'a>(
    entries: &'a [ChatEntry],
    wire: &'a [LibraryEntryWire],
) -> Vec<(&'a ChatEntry, &'a LibraryEntryWire)> {
    let mut pairs = Vec::new();
    let mut shown: Vec<String> = Vec::new();
    for entry in entries {
        let text = display_ref(&entry.reference, false);
        if !shown.contains(&text) {
            shown.push(text);
        }
    }
    for text in shown {
        let owners = entries
            .iter()
            .filter(|entry| display_ref(&entry.reference, false) == text);
        let reports = wire.iter().filter(|report| report.reference == text);
        pairs.extend(owners.zip(reports));
    }
    pairs
}

#[cfg(test)]
mod tests;

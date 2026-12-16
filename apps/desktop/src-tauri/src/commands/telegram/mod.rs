//! The Telegram module's commands (Q69): which archive is read and what is in it, a check,
//! a JSON export of one chat and opening a link to a message (here); the collector and the
//! library ([`control`]); the archive's upkeep, the account's dialogs, media and the import of
//! ChatImport's settings ([`upkeep`]).
//!
//! Searching is in [`super::knowledge`]. Only the collector talks to Telegram.

pub mod archive;
pub mod control;
pub mod host;
pub mod link;
pub mod upkeep;

#[cfg(test)]
mod tests;

use std::sync::Arc;

use tauri::{AppHandle, Runtime, State};

use super::blocking;
use super::knowledge::{Places, emitter};
use crate::dto::{
    TelegramArchiveChoice, TelegramArchiveStatus, TelegramCheckIssue, TelegramExportResult,
};
use crate::error::{CommandError, CommandResult, code};
use crate::state::AppState;

/// Which archive is read and what is in it.
#[tauri::command]
pub async fn telegram_archive_status<R: Runtime>(
    app: AppHandle<R>,
    state: State<'_, AppState>,
) -> CommandResult<TelegramArchiveStatus> {
    let (host, emit) = (Arc::clone(&state.knowledge), emitter(&app));
    blocking(move || archive::status(&Places::resolve()?, &host, emit)).await
}

/// Reads another archive: a folder, the demo, or the default place.
#[tauri::command]
pub async fn telegram_set_archive<R: Runtime>(
    app: AppHandle<R>,
    state: State<'_, AppState>,
    choice: TelegramArchiveChoice,
) -> CommandResult<TelegramArchiveStatus> {
    if matches!(&choice, TelegramArchiveChoice::Path { path } if path.trim().is_empty()) {
        return Err(CommandError::coded(
            code::NO_FOLDER,
            "no archive folder was given",
        ));
    }
    let (host, emit) = (Arc::clone(&state.knowledge), emitter(&app));
    blocking(move || archive::set_archive(&Places::resolve()?, &host, emit, &choice)).await
}

/// Compares the parts, `state.json` and the media of every chat. Changes nothing.
#[tauri::command]
pub async fn telegram_check() -> CommandResult<Vec<TelegramCheckIssue>> {
    blocking(|| archive::check(&Places::resolve()?)).await
}

/// Writes one chat as a JSON file into the archive's `_exports` folder. Sender names are in
/// the file only when `names` is set.
#[tauri::command]
pub async fn telegram_export_json(
    chat_id: i64,
    names: bool,
) -> CommandResult<TelegramExportResult> {
    blocking(move || archive::export_json(&Places::resolve()?, chat_id, names)).await
}

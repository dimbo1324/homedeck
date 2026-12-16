//! The archive's upkeep and the collector's extras: the account's dialogs for the library,
//! a recheck, digging deeper, a trim with its preview, a repair, the media settings and the
//! import of ChatImport's settings.
//!
//! A job that writes goes through the running collector when there is one — it holds the
//! archive lock and the chats' own locks — and otherwise takes the archive lock itself, so
//! the window never races a writer.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use homedeck_chats::integrity;
use homedeck_chats::library::{self, Library};
use homedeck_chats::lock::ArchiveLock;
use homedeck_chats::refs::{RefKind, parse_ref};
use homedeck_chats::state::lower_floor;
use homedeck_chats::textnorm::{casefold, fold};
use homedeck_chats::trim::{Trimmer, preview_percent};
use homedeck_telegram::import::{ImportPlan, apply_import, default_source_dir, plan_import};
use homedeck_telegram::settings::MEDIA_TYPES;
use homedeck_telegram::{
    Clock, CommandReply, DialogInfo, ServiceCommand, SystemClock, paths as telegram_paths,
    settings as telegram_settings,
};
use tauri::State;

use super::blocking;
use super::control::{archive_root, paths, settings_view};
use crate::dto::{
    TelegramCheckIssue, TelegramDialog, TelegramImportPreview, TelegramImportSkipped,
    TelegramMediaSettings, TelegramSettingsView, TelegramTrimChat, TelegramTrimSummary,
};
use crate::error::{CommandError, CommandResult, code};
use crate::state::AppState;

/// The shares of the oldest history a trim may remove (the engine refuses any other).
const TRIM_SHARES: [u8; 3] = [25, 50, 75];

fn not_running() -> CommandError {
    CommandError::coded(
        code::COLLECTOR_NOT_RUNNING,
        "the collector is not running; start it first",
    )
}

fn other_reply() -> CommandError {
    CommandError::new("the engine answered with something else")
}

/// The archive locked by this window, for a job while no collector runs.
fn locked_archive() -> CommandResult<ArchiveLock> {
    Ok(ArchiveLock::acquire(&archive_root()?)?)
}

/// Whether a library entry names this dialog: by id, by username or by its exact title.
fn names_dialog(library: &Library, dialog: &DialogInfo) -> bool {
    library.entries.iter().any(|entry| {
        let parsed = parse_ref(&entry.reference);
        match parsed.kind() {
            RefKind::Numeric => parsed.number() == Some(dialog.chat_id),
            RefKind::Public => parsed.username() == dialog.username.as_deref().map(casefold),
            RefKind::Title => fold(parsed.value()) == fold(&dialog.title),
            RefKind::Invite => false,
        }
    })
}

/// The groups and channels of the account, each with what to add to the library for it.
#[tauri::command]
pub async fn telegram_dialogs(state: State<'_, AppState>) -> CommandResult<Vec<TelegramDialog>> {
    let host = Arc::clone(&state.telegram);
    blocking(move || -> CommandResult<Vec<TelegramDialog>> {
        if !host.is_running() {
            return Err(not_running());
        }
        let CommandReply::Dialogs(dialogs) = host.command(ServiceCommand::ListDialogs)? else {
            return Err(other_reply());
        };
        let library = library::load_library(&telegram_paths::library_path(&paths()?))
            .map_err(CommandError::new)?;
        Ok(dialogs
            .iter()
            .map(|dialog| TelegramDialog {
                chat_id: dialog.chat_id,
                kind: dialog.kind.as_str().to_string(),
                title: dialog.title.clone(),
                username: dialog.username.clone(),
                reference: dialog
                    .username
                    .as_ref()
                    .map_or_else(|| dialog.chat_id.to_string(), |name| format!("@{name}")),
                in_library: names_dialog(&library, dialog),
            })
            .collect())
    })
    .await
}

/// Compares the recent days of one chat, or of every chat, with Telegram.
#[tauri::command]
pub async fn telegram_recheck(
    state: State<'_, AppState>,
    chat: Option<i64>,
    days: Option<u32>,
) -> CommandResult<usize> {
    let host = Arc::clone(&state.telegram);
    blocking(move || -> CommandResult<usize> {
        if !host.is_running() {
            return Err(not_running());
        }
        match host.command(ServiceCommand::Recheck { chat, days })? {
            CommandReply::Chats(count) => Ok(count),
            _ => Err(other_reply()),
        }
    })
    .await
}

/// Lowers the floor of one chat, or of every chat, so older history is fetched again.
#[tauri::command]
pub async fn telegram_backfill_deeper(
    state: State<'_, AppState>,
    chat: Option<i64>,
) -> CommandResult<usize> {
    let host = Arc::clone(&state.telegram);
    blocking(move || -> CommandResult<usize> {
        if host.is_running() {
            return match host.command(ServiceCommand::BackfillDeeper { chat })? {
                CommandReply::Chats(count) => Ok(count),
                _ => Err(other_reply()),
            };
        }
        let lock = locked_archive()?;
        let lowered = lower_floor(&lock, chat, SystemClock.now()).map_err(CommandError::from)?;
        Ok(lowered.chats.len())
    })
    .await
}

fn checked_share(percent: u8) -> CommandResult<u8> {
    if TRIM_SHARES.contains(&percent) {
        Ok(percent)
    } else {
        Err(CommandError::coded(
            code::TELEGRAM_SETTINGS_INVALID,
            "a trim removes 25, 50 or 75 percent",
        ))
    }
}

/// What a trim of the oldest `percent` would remove. Reads only.
#[tauri::command]
pub async fn telegram_trim_preview(
    percent: u8,
    chat: Option<i64>,
) -> CommandResult<TelegramTrimSummary> {
    blocking(move || -> CommandResult<TelegramTrimSummary> {
        let percent = checked_share(percent)?;
        let preview =
            preview_percent(&archive_root()?, percent, chat).map_err(CommandError::from)?;
        Ok(TelegramTrimSummary {
            applied: false,
            percent,
            records: preview.records_deleted(),
            parts: preview.parts_deleted() as u64,
            bytes: preview.bytes_freed(),
            chats: preview
                .chats
                .iter()
                .filter(|chat| chat.records_deleted > 0)
                .map(|chat| TelegramTrimChat {
                    chat_id: chat.chat_id,
                    title: chat.title.clone(),
                    records: chat.records_deleted,
                })
                .collect(),
        })
    })
    .await
}

/// Deletes the oldest `percent` of the history of one chat or of every chat. Cannot be undone.
#[tauri::command]
pub async fn telegram_trim(
    state: State<'_, AppState>,
    percent: u8,
    chat: Option<i64>,
) -> CommandResult<TelegramTrimSummary> {
    let host = Arc::clone(&state.telegram);
    blocking(move || -> CommandResult<TelegramTrimSummary> {
        let percent = checked_share(percent)?;
        let (records, parts, bytes) = if host.is_running() {
            match host.command(ServiceCommand::Trim { percent, chat })? {
                CommandReply::Trimmed(done) => {
                    (done.records_trimmed, done.parts_deleted, done.freed_bytes)
                }
                _ => return Err(other_reply()),
            }
        } else {
            let lock = locked_archive()?;
            let done = Trimmer::new(&lock, SystemClock)
                .trim_percent(percent, chat)
                .map_err(CommandError::from)?;
            (
                done.trimmed_records,
                done.deleted_parts.len(),
                done.freed_bytes,
            )
        };
        Ok(TelegramTrimSummary {
            applied: true,
            percent,
            records,
            parts: parts as u64,
            bytes,
            chats: Vec::new(),
        })
    })
    .await
}

/// Fixes what can be fixed: `state.json` rebuilt from the parts, a month rewrite finished.
#[tauri::command]
pub async fn telegram_repair(state: State<'_, AppState>) -> CommandResult<Vec<TelegramCheckIssue>> {
    let host = Arc::clone(&state.telegram);
    blocking(move || -> CommandResult<Vec<TelegramCheckIssue>> {
        let issues = if host.is_running() {
            match host.command(ServiceCommand::Check { repair: true })? {
                CommandReply::Checked(issues) => issues,
                _ => return Err(other_reply()),
            }
        } else {
            let lock = locked_archive()?;
            integrity::repair(&lock, SystemClock.now()).map_err(CommandError::from)?
        };
        Ok(issues.into_iter().map(TelegramCheckIssue::from).collect())
    })
    .await
}

/// Media downloads: on or off, which kinds, and the largest file. Applies at the next start
/// of the collector.
#[tauri::command]
pub async fn telegram_set_media(
    media: TelegramMediaSettings,
) -> CommandResult<TelegramSettingsView> {
    blocking(move || -> CommandResult<TelegramSettingsView> {
        if let Some(kind) = media
            .types
            .iter()
            .find(|kind| !MEDIA_TYPES.contains(&kind.as_str()))
        {
            return Err(CommandError::coded(
                code::TELEGRAM_SETTINGS_INVALID,
                format!("{kind:?} is not a media type"),
            ));
        }
        let paths = paths()?;
        let mut settings = telegram_settings::load(&paths);
        settings.media.enabled = media.enabled;
        settings.media.types = media.types;
        settings.media.max_file_mb = media.max_file_mb;
        telegram_settings::save(&paths, &settings)?;
        Ok(settings_view(&paths))
    })
    .await
}

/// ChatImport's folder: the one the person chose, which must be absolute, or the default.
fn import_source(folder: Option<String>) -> CommandResult<PathBuf> {
    match folder
        .as_deref()
        .map(str::trim)
        .filter(|text| !text.is_empty())
    {
        Some(text) if Path::new(text).is_absolute() => Ok(PathBuf::from(text)),
        Some(_) => Err(CommandError::coded(
            code::NOT_ABSOLUTE,
            "ChatImport's folder must be an absolute path",
        )),
        None => default_source_dir().ok_or_else(|| {
            CommandError::coded(code::NO_FOLDER, "ChatImport's folder is unknown here")
        }),
    }
}

fn plan(folder: Option<String>) -> CommandResult<(homedeck_core::AppPaths, ImportPlan)> {
    let paths = paths()?;
    let plan = plan_import(
        &import_source(folder)?,
        &telegram_settings::load(&paths),
        &telegram_paths::library_path(&paths),
    )?;
    Ok((paths, plan))
}

fn preview(plan: &ImportPlan, applied: bool) -> TelegramImportPreview {
    TelegramImportPreview {
        source: homedeck_core::display_path(&plan.source),
        applied,
        imported: plan.imported.clone(),
        skipped: plan
            .skipped
            .iter()
            .map(|skip| TelegramImportSkipped {
                key: skip.key.clone(),
                reason: skip.reason.clone(),
            })
            .collect(),
        api_hash: plan.api_hash.is_some(),
        library: plan
            .library
            .as_ref()
            .map(|library| homedeck_core::display_path(&library.path)),
        library_entries: plan
            .library
            .as_ref()
            .map_or(0, |library| library.entries as u64),
        library_kept: plan
            .library
            .as_ref()
            .is_some_and(|library| library.kept_existing),
        archive_root: plan
            .archive_root
            .as_deref()
            .map(homedeck_core::display_path),
    }
}

/// What importing ChatImport's settings would do. Writes nothing.
#[tauri::command]
pub async fn telegram_import_preview(
    folder: Option<String>,
) -> CommandResult<TelegramImportPreview> {
    blocking(move || -> CommandResult<TelegramImportPreview> {
        let (_, plan) = plan(folder)?;
        Ok(preview(&plan, false))
    })
    .await
}

/// Imports ChatImport's settings, its library and its archive folder. Refused while the
/// collector runs: it reads its settings only when it starts.
#[tauri::command]
pub async fn telegram_import_apply(
    state: State<'_, AppState>,
    folder: Option<String>,
) -> CommandResult<TelegramImportPreview> {
    let host = Arc::clone(&state.telegram);
    blocking(move || -> CommandResult<TelegramImportPreview> {
        if host.is_running() {
            return Err(CommandError::coded(
                code::COLLECTOR_RUNNING,
                "stop the collector before importing settings",
            ));
        }
        let (paths, plan) = plan(folder)?;
        apply_import(&paths, &plan)?;
        Ok(preview(&plan, true))
    })
    .await
}

#[cfg(test)]
mod tests {
    use homedeck_telegram::DialogKind;

    use super::*;

    fn library(text: &str) -> Library {
        library::parse_library(text).expect("a valid library")
    }

    #[test]
    fn a_dialog_is_in_the_library_by_id_username_or_title_but_never_by_an_invite() {
        let mut public = DialogInfo::new(-1001, "Bancos Uruguay", DialogKind::Supergroup);
        public.username = Some("BancosUY".to_string());
        let private = DialogInfo::new(-1002, "Vivienda", DialogKind::Channel);
        assert!(names_dialog(
            &library("[[chat]]\nref = \"@bancosuy\"\n"),
            &public
        ));
        assert!(names_dialog(
            &library("[[chat]]\nref = \"-1002\"\n"),
            &private
        ));
        assert!(names_dialog(
            &library("[[chat]]\nref = \"vivienda\"\n"),
            &private
        ));
        assert!(!names_dialog(
            &library("[[chat]]\nref = \"t.me/+AbCdEfGh123\"\n"),
            &private
        ));
    }

    #[test]
    fn only_the_three_shares_are_accepted_for_a_trim() {
        for share in TRIM_SHARES {
            assert_eq!(checked_share(share).expect("allowed"), share);
        }
        for share in [0, 10, 100] {
            assert!(checked_share(share).is_err());
        }
    }

    #[test]
    fn a_relative_chatimport_folder_is_refused() {
        let error = import_source(Some("ChatImport".to_string())).expect_err("relative");
        assert_eq!(error.code, Some(code::NOT_ABSOLUTE));
        let absolute = std::env::temp_dir().join("ChatImport");
        assert_eq!(
            import_source(Some(absolute.display().to_string())).expect("absolute"),
            absolute
        );
    }
}

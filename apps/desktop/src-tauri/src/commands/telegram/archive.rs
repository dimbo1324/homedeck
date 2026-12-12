//! Which archive the module reads, what is in it, and the read-only actions on it.
//!
//! Nothing here writes into an archive except two things: the demo archive, which is
//! homedeck's own, and the JSON export into `_exports` under the archive's lock.

use std::path::{Path, PathBuf};

use homedeck_chats::archive_settings::{self, ArchiveSettings};
use homedeck_chats::integrity;
use homedeck_chats::layout::{find_chat_folder, iter_chat_folders, list_parts};
use homedeck_chats::lock::ArchiveLock;
use homedeck_chats::reader::first_message;
use homedeck_chats::root::{holds_chats, is_cloud_synced};
use homedeck_chats::state::{ChatState, load_state};
use homedeck_chats::{UtcSeconds, demo, export};

use crate::commands::knowledge::{Active, EmitIndex, KnowledgeHost, Places, keep_indexed};
use crate::dto::{
    TelegramArchiveChoice, TelegramArchiveStatus, TelegramChatSummary, TelegramCheckIssue,
    TelegramExportResult,
};
use crate::error::{CommandError, CommandResult, code};

const CLOUD_VARIABLES: [&str; 3] = ["OneDrive", "OneDriveConsumer", "OneDriveCommercial"];

fn now() -> UtcSeconds {
    UtcSeconds(homedeck_core::time::unix_timestamp_now())
}

fn cloud_dirs() -> Vec<PathBuf> {
    CLOUD_VARIABLES
        .iter()
        .filter_map(std::env::var_os)
        .map(PathBuf::from)
        .collect()
}

fn summary(folder: &Path, state: &ChatState) -> TelegramChatSummary {
    let parts = list_parts(folder).unwrap_or_default();
    let oldest = first_message(&parts, true)
        .ok()
        .flatten()
        .map(|message| message.date.0);
    TelegramChatSummary {
        chat_id: state.chat_id,
        title: if state.title.is_empty() {
            folder
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default()
        } else {
            state.title.clone()
        },
        folder: folder
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default(),
        records: state.total_records(),
        parts: state.chunks.len() as u64,
        bytes: state.chunks.values().map(|chunk| chunk.bytes).sum(),
        oldest,
        newest: state.newest_date.map(|date| date.0),
        phase: state.phase.clone(),
        floor_reason: state.floor_reason.clone(),
    }
}

fn describe(active: &Active, cloud: &[PathBuf]) -> TelegramArchiveStatus {
    let root = &active.archive.root;
    let mut chats = Vec::new();
    let mut unreadable = 0;
    if let Ok(folders) = iter_chat_folders(root) {
        for folder in folders {
            match load_state(&folder) {
                Ok(Some(state)) => chats.push(summary(&folder, &state)),
                _ => unreadable += 1,
            }
        }
    }
    chats.sort_by(|a, b| {
        (a.title.to_lowercase(), a.chat_id).cmp(&(b.title.to_lowercase(), b.chat_id))
    });
    TelegramArchiveStatus {
        root: homedeck_core::display_path(root),
        source: active.archive.kind.as_str().to_string(),
        is_demo: active.archive.is_demo(),
        exists: root.is_dir(),
        cloud_synced: is_cloud_synced(root, cloud),
        records: chats.iter().map(|chat| chat.records).sum(),
        bytes: chats.iter().map(|chat| chat.bytes).sum(),
        chats,
        unreadable_chats: unreadable,
    }
}

/// The archive in use. Looking at it starts the indexer; a stale demo archive is made again
/// first, so that its newest messages are recent.
pub fn status(
    places: &Places,
    host: &KnowledgeHost,
    emit: EmitIndex,
) -> CommandResult<TelegramArchiveStatus> {
    let active = places.active()?;
    if active.archive.is_demo() {
        demo::ensure_demo_archive(&active.archive.root, now())?;
    }
    keep_indexed(host, &active, emit);
    Ok(describe(&active, &cloud_dirs()))
}

/// Components in lower case, as comparisons of folders on Windows and macOS need.
fn components(path: &Path) -> Vec<String> {
    path.components()
        .map(|part| part.as_os_str().to_string_lossy().to_lowercase())
        .collect()
}

fn overlaps(a: &Path, b: &Path) -> bool {
    let (a, b) = (components(a), components(b));
    a.starts_with(&b) || b.starts_with(&a)
}

fn not_an_archive(message: impl std::fmt::Display) -> CommandError {
    CommandError::coded(code::NOT_AN_ARCHIVE, message)
}

/// A folder the person chose as the archive, checked and in its plain spelling.
pub fn checked_archive_folder(path: &str, places: &Places) -> CommandResult<PathBuf> {
    let raw = Path::new(path.trim());
    if raw.as_os_str().is_empty() || !raw.is_absolute() {
        return Err(CommandError::coded(
            code::NOT_ABSOLUTE,
            "the archive folder must be an absolute path",
        ));
    }
    let meta = std::fs::symlink_metadata(raw).map_err(CommandError::from)?;
    if meta.file_type().is_symlink() {
        return Err(CommandError::coded(
            code::ROOT_IS_LINK,
            "the archive folder is a link; choose the folder itself",
        ));
    }
    let folder = homedeck_core::canonicalize_existing(raw).map_err(CommandError::from)?;
    if !folder.is_dir() {
        return Err(CommandError::coded(
            code::NOT_A_FOLDER,
            "this is not a folder",
        ));
    }
    for private in [&places.settings_dir, &places.data_dir] {
        let private = homedeck_core::canonicalize_existing(private).unwrap_or(private.clone());
        if overlaps(&folder, &private) {
            return Err(not_an_archive(
                "the archive must be apart from homedeck's own folders",
            ));
        }
    }
    if !holds_chats(&folder) {
        return Err(not_an_archive(
            "no chat of the archive's format is in this folder",
        ));
    }
    Ok(folder)
}

/// Changes which archive is read, and returns the status of the new one.
pub fn set_archive(
    places: &Places,
    host: &KnowledgeHost,
    emit: EmitIndex,
    choice: &TelegramArchiveChoice,
) -> CommandResult<TelegramArchiveStatus> {
    let current = archive_settings::load(&places.settings_dir)?;
    let next = match choice {
        TelegramArchiveChoice::Path { path } => ArchiveSettings {
            archive_root: Some(checked_archive_folder(path, places)?),
            use_demo: false,
        },
        TelegramArchiveChoice::Demo => ArchiveSettings {
            use_demo: true,
            ..current
        },
        TelegramArchiveChoice::Default => ArchiveSettings {
            archive_root: None,
            use_demo: false,
        },
    };
    if next.use_demo {
        demo::ensure_demo_archive(&archive_settings::demo_root(&places.data_dir), now())?;
    }
    archive_settings::save(&places.settings_dir, &next)?;
    status(places, host, emit)
}

/// The read-only comparison of the parts, `state.json` and the media of every chat.
pub fn check(places: &Places) -> CommandResult<Vec<TelegramCheckIssue>> {
    let active = places.active()?;
    if !active.archive.root.is_dir() {
        return Err(not_an_archive("there is no archive folder"));
    }
    Ok(integrity::check(&active.archive.root)?
        .into_iter()
        .map(|issue| TelegramCheckIssue {
            chat_id: issue.chat_id,
            folder: issue.folder,
            severity: issue.severity.as_str().to_string(),
            message: issue.message,
        })
        .collect())
}

/// One chat as a JSON file in the archive's `_exports` folder, under the archive's lock.
pub fn export_json(
    places: &Places,
    chat_id: i64,
    names: bool,
) -> CommandResult<TelegramExportResult> {
    let active = places.active()?;
    let root = &active.archive.root;
    if !root.is_dir() {
        return Err(not_an_archive("there is no archive folder"));
    }
    let _lock = ArchiveLock::acquire(root)?;
    let folder = find_chat_folder(root, chat_id)?
        .ok_or_else(|| CommandError::coded(code::UNKNOWN_CHAT, "the archive has no such chat"))?;
    let report = export::export_json(&folder, None, names)?;
    Ok(TelegramExportResult {
        path: homedeck_core::display_path(&report.path),
        records: report.records,
        skipped: report.skipped,
    })
}

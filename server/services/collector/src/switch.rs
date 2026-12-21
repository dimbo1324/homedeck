//! `storage_switch` (docs/storage-parts.md, "The switch"): the archive continues in another
//! part. Run by the collector with its facade stopped, so nothing writes while it copies.
//!
//! Order, which is what makes a crash harmless: the new part is marked `copying`, its chats
//! are copied, it is marked `copied`, the old part's file is written, the registry names the
//! new part, and only then is the new part marked `live`. Until the registry is written the
//! old part stays the archive and the whole thing may be run again; the new part may be
//! rewritten only while its `part.json` says it holds nothing but what a switch copied.

use std::collections::BTreeMap;

use homedeck_chats::ChatsError;
use homedeck_chats::layout::iter_chat_folders;
use homedeck_chats::lock::ArchiveLock;
use homedeck_chats::state::scan_chat_folders;
use jiff::Timestamp;
use server_common::storage::{
    ArchiveState, ChatSpan, Kind, PartMeta, Registry, Storage, StorageError,
};

use crate::host::Site;
use crate::settings;
use crate::wipe;

mod copy;

#[derive(Debug, thiserror::Error)]
pub(crate) enum SwitchError {
    #[error("the storage registry cannot be used: {0}")]
    Registry(StorageError),
    #[error("part {0} is not in the registry")]
    UnknownPart(u32),
    #[error("part {0} is not attached")]
    PartOffline(u32),
    #[error("part {0} belongs to another installation")]
    ForeignPart(u32),
    #[error("part {0} already holds the archive")]
    AlreadyActive(u32),
    #[error("the archive is in part {0}, which is not attached, so nothing can be copied from it")]
    SourceOffline(u32),
    #[error("part {0} holds messages of its own and is not rewritten")]
    PartInUse(u32),
    #[error("{0} chat folders cannot be read right now; nothing was changed")]
    Unreadable(usize),
    #[error("the archive is in use by another process")]
    ArchiveBusy,
    #[error("the collector's settings cannot be read: {0}")]
    Settings(String),
    #[error("a part file cannot be read or written: {0}")]
    PartFile(StorageError),
    #[error("the registry changed while the archive was copied; nothing was switched")]
    RegistryChanged,
    #[error("the copy failed ({0})")]
    Io(String),
}

impl SwitchError {
    pub(crate) fn code(&self) -> &'static str {
        match self {
            Self::Registry(_) => "registry_unreadable",
            Self::UnknownPart(_) => "unknown_part",
            Self::PartOffline(_) => "part_offline",
            Self::ForeignPart(_) => "foreign_part",
            Self::AlreadyActive(_) => "already_active",
            Self::SourceOffline(_) => "source_offline",
            Self::PartInUse(_) => "part_in_use",
            Self::Unreadable(_) => "state_unreadable",
            Self::ArchiveBusy => "archive_busy",
            Self::Settings(_) => "invalid_settings",
            Self::PartFile(_) => "part_file",
            Self::RegistryChanged => "registry_changed",
            Self::Io(_) => "switch_failed",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Switched {
    pub(crate) number: u32,
    pub(crate) chats: usize,
    pub(crate) files: u64,
    pub(crate) bytes: u64,
    pub(crate) skipped_folders: usize,
}

/// The places between two writes, where a test can stop a switch as a crash would.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Point {
    Opened,
    ChatCopied(usize),
    Copied,
    Sealed,
    Registered,
}

fn lock_error(error: &ChatsError) -> SwitchError {
    match error {
        ChatsError::Locked { .. } => SwitchError::ArchiveBusy,
        _ => SwitchError::Io("lock".to_string()),
    }
}

/// Everything that can be known without touching the archive: the target is another part of
/// this installation, attached and online, holds nothing of its own, and the part the archive
/// is in now can be read. Returns the target's `part.json`.
fn check_target(storage: &Storage, target: u32) -> Result<PartMeta, SwitchError> {
    let source = storage.active(Kind::Archive);
    if target == source {
        return Err(SwitchError::AlreadyActive(target));
    }
    if storage.registry().part(target).is_none() {
        return Err(SwitchError::UnknownPart(target));
    }
    if !storage.is_online(target) {
        return Err(SwitchError::PartOffline(target));
    }
    storage.verify_part(target).map_err(|error| match error {
        StorageError::ForeignPart { .. } => SwitchError::ForeignPart(target),
        StorageError::NotAttached(_) => SwitchError::PartOffline(target),
        other => SwitchError::PartFile(other),
    })?;
    if !storage.is_online(source) {
        return Err(SwitchError::SourceOffline(source));
    }
    let meta = storage.read_meta(target).map_err(SwitchError::PartFile)?;
    if !meta.archive.is_rewritable() {
        return Err(SwitchError::PartInUse(target));
    }
    Ok(meta)
}

/// The refusals that need no stopped collector, so that a wrong request does not interrupt
/// collection. Blocking.
pub(crate) fn preflight(site: &Site, target: u32) -> Result<(), SwitchError> {
    let storage = site.storage().map_err(SwitchError::Registry)?;
    check_target(&storage, target).map(drop)
}

/// Blocking. Loads the registry and the recheck window itself, so it sees the files as they
/// are now that the facade is stopped.
pub(crate) fn run_from_disk(site: &Site, target: u32) -> Result<Switched, SwitchError> {
    let storage = site.storage().map_err(SwitchError::Registry)?;
    let days = settings::load(&site.paths.telegram_json(), None)
        .map_err(|error| SwitchError::Settings(error.to_string()))?
        .recheck
        .days;
    run(&storage, target, days, Timestamp::now())
}

pub(crate) fn run(
    storage: &Storage,
    target: u32,
    days: u32,
    now: Timestamp,
) -> Result<Switched, SwitchError> {
    run_with(storage, target, days, now, &mut |_| Ok(()))
}

pub(crate) fn run_with(
    storage: &Storage,
    target: u32,
    days: u32,
    now: Timestamp,
    at: &mut dyn FnMut(Point) -> Result<(), SwitchError>,
) -> Result<Switched, SwitchError> {
    let source = storage.active(Kind::Archive);
    let mut target_meta = check_target(storage, target)?;
    let (Some(source_dir), Some(target_dir)) = (
        storage.dir(source, Kind::Archive),
        storage.dir(target, Kind::Archive),
    ) else {
        return Err(SwitchError::UnknownPart(target));
    };
    let mut source_meta = storage.read_meta(source).map_err(SwitchError::PartFile)?;

    let _source_lock = ArchiveLock::acquire(&source_dir).map_err(|error| lock_error(&error))?;
    let _target_lock = ArchiveLock::acquire(&target_dir).map_err(|error| lock_error(&error))?;

    let scanned = scan_chat_folders(&source_dir)
        .map_err(|_| SwitchError::Io("archive".to_string()))?
        .one_per_chat();
    if !scanned.unreadable.is_empty() {
        return Err(SwitchError::Unreadable(scanned.unreadable.len()));
    }
    let folders = iter_chat_folders(&source_dir)
        .map_err(|_| SwitchError::Io("archive".to_string()))?
        .len();
    let skipped_folders = folders.saturating_sub(scanned.chats.len());

    let leftovers = iter_chat_folders(&target_dir)
        .map_err(|_| SwitchError::Io("archive".to_string()))?
        .len();
    if target_meta.archive == ArchiveState::Empty && leftovers > 0 {
        return Err(SwitchError::PartInUse(target));
    }

    target_meta.archive = ArchiveState::Copying;
    target_meta.sealed_at = None;
    target_meta.chats.clear();
    storage
        .write_meta(&target_meta)
        .map_err(SwitchError::PartFile)?;
    at(Point::Opened)?;
    if leftovers > 0 {
        wipe::wipe_archive(&target_dir)
            .map_err(|_| SwitchError::Io("the earlier copy could not be cleared".to_string()))?;
    }

    let first_month = copy::first_month(now, days);
    let mut spans: BTreeMap<i64, ChatSpan> = BTreeMap::new();
    let (mut files, mut bytes) = (0_u64, 0_u64);
    for (index, chat) in scanned.chats.iter().enumerate() {
        let copied = copy::copy_chat(&chat.folder, &chat.state, &target_dir, &first_month)?;
        files += copied.files;
        bytes += copied.bytes;
        if let Some(span) = copied.span {
            spans.insert(chat.state.chat_id, span);
        }
        at(Point::ChatCopied(index))?;
    }

    target_meta.archive = ArchiveState::Copied;
    target_meta.chats = spans;
    storage
        .write_meta(&target_meta)
        .map_err(SwitchError::PartFile)?;
    at(Point::Copied)?;

    source_meta.archive = ArchiveState::Live;
    source_meta.sealed_at = Some(now);
    source_meta.chats = scanned
        .chats
        .iter()
        .filter_map(|chat| {
            copy::span_of(&chat.folder, &chat.state.chunks).map(|span| (chat.state.chat_id, span))
        })
        .collect();
    storage
        .write_meta(&source_meta)
        .map_err(SwitchError::PartFile)?;
    at(Point::Sealed)?;

    write_active(storage, source, target)?;
    at(Point::Registered)?;

    target_meta.archive = ArchiveState::Live;
    storage
        .write_meta(&target_meta)
        .map_err(SwitchError::PartFile)?;

    Ok(Switched {
        number: target,
        chats: scanned.chats.len(),
        files,
        bytes,
        skipped_folders,
    })
}

/// Writes the new active part of the archive into the registry as it is on disk now, not as it
/// was when the switch began: the copy takes long, and the control API or `storage.ps1` may
/// have written the registry meanwhile (backups' and exports' entries, a detached part). Only
/// `active.archive` changes, and only if the target is still there and attached and the
/// source is still the active part.
fn write_active(storage: &Storage, source: u32, target: u32) -> Result<(), SwitchError> {
    let current = Registry::read(storage.registry_path())
        .map_err(SwitchError::Registry)?
        .unwrap_or_else(|| storage.registry().clone());
    let target_ok = current.part(target).is_some_and(|entry| entry.attached);
    if !target_ok || current.active.archive != source {
        return Err(SwitchError::RegistryChanged);
    }
    current
        .with_active(Kind::Archive, target)
        .and_then(|next| next.write(storage.registry_path()))
        .map_err(SwitchError::Registry)
}

/// The part the archive is written to must say so: a switch that stopped after the registry
/// was written leaves it `copied`, and one that stopped before leaves the old part with a
/// `sealed_at` it does not deserve. Both are put right at every start, before anything writes.
pub(crate) fn ensure_active_meta(storage: &Storage) -> Result<(), StorageError> {
    let number = storage.active(Kind::Archive);
    let mut meta = storage.read_meta(number)?;
    if meta.archive == ArchiveState::Live && meta.sealed_at.is_none() {
        return Ok(());
    }
    meta.archive = ArchiveState::Live;
    meta.sealed_at = None;
    storage.write_meta(&meta)
}

#[cfg(test)]
mod tests;

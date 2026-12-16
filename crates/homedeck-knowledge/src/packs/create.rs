//! Making a pack: a copy of whole months of some chats, or the same copy followed by taking
//! those months out of the live archive.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use homedeck_chats::fileio::{append_line, unlink_file};
use homedeck_chats::layout::{
    JOURNAL_SUFFIX, is_month_key, iter_chat_folders, list_parts, packs_dir, parse_part_name,
    trim_log_path,
};
use homedeck_chats::lock::ArchiveLock;
use homedeck_chats::reader::{first_message, scan_part};
use homedeck_chats::state::{ChatState, ChunkInfo, load_state, save_state};
use homedeck_chats::trim::TrimLogEntry;
use homedeck_chats::{ChatsError, UtcSeconds};

use super::files::write_checksums;
use super::verify::verify_pack;
use super::{
    ARCHIVE_DIR, FLOOR_REASON_PACKED, KIND_TELEGRAM_ARCHIVE, MANIFEST_FILE, PackChat, PackManifest,
    PacksError, Result, checked_id,
};
use crate::ids::new_id;

const MAX_TITLE_CHARS: usize = 200;
const PAUSED: &str = "paused";

/// Whole months of some chats. Months are `YYYY-MM`, both ends included.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PackSelection {
    /// Empty means every chat.
    pub chats: Vec<i64>,
    pub since_month: Option<String>,
    pub until_month: Option<String>,
}

impl PackSelection {
    fn takes(&self, chat_id: i64, month: &str) -> bool {
        (self.chats.is_empty() || self.chats.contains(&chat_id))
            && self
                .since_month
                .as_deref()
                .is_none_or(|since| month >= since)
            && self
                .until_month
                .as_deref()
                .is_none_or(|until| month <= until)
    }

    fn check(&self) -> Result<()> {
        for month in [&self.since_month, &self.until_month].into_iter().flatten() {
            if !is_month_key(month) {
                return Err(PacksError::Nothing(format!(
                    "{month:?} is not a month like 2026-11"
                )));
            }
        }
        Ok(())
    }
}

fn month_start(month: &str) -> Option<UtcSeconds> {
    UtcSeconds::parse(&format!("{month}-01T00:00:00Z"))
}

pub(super) fn next_month(month: &str) -> Option<String> {
    let (year, number) = month.split_once('-')?;
    let (year, number): (u16, u8) = (year.parse().ok()?, number.parse().ok()?);
    Some(if number == 12 {
        format!("{:04}-01", year + 1)
    } else {
        format!("{year:04}-{:02}", number + 1)
    })
}

/// What was copied of one chat.
struct Staged {
    folder: PathBuf,
    state: ChatState,
    parts: Vec<(String, PathBuf)>,
}

fn month_of_part(path: &Path) -> Option<String> {
    let name = path.file_name()?.to_str()?;
    parse_part_name(name).map(|(month, _)| month.to_string())
}

fn check_title(title: &str) -> Result<String> {
    let title = title.trim();
    if title.is_empty() || title.chars().count() > MAX_TITLE_CHARS {
        return Err(PacksError::Manifest(
            "a title is 1 to 200 characters".to_string(),
        ));
    }
    Ok(title.to_string())
}

fn has_unfinished_rewrite(folder: &Path) -> bool {
    fs::read_dir(folder)
        .map(|entries| {
            entries.flatten().any(|entry| {
                entry
                    .file_name()
                    .to_string_lossy()
                    .ends_with(JOURNAL_SUFFIX)
            })
        })
        .unwrap_or(false)
}

/// Copies the selected parts into a new folder next to the finished packs and moves it into
/// place whole, so a pack that exists is a pack that is complete.
fn stage_pack(
    archive_root: &Path,
    packs_root: &Path,
    title: &str,
    takes: &dyn Fn(i64, &str) -> bool,
    now: UtcSeconds,
) -> Result<(PackManifest, PathBuf, Vec<Staged>)> {
    let title = check_title(title)?;
    let id = new_id();
    let building = packs_root.join(format!(".building-{id}"));
    fs::create_dir_all(building.join(ARCHIVE_DIR))
        .map_err(|source| PacksError::io("create", &building, source))?;
    let outcome = copy_parts(archive_root, &building, takes, &title, &id, now);
    let (manifest, staged) = match outcome {
        Ok(done) => done,
        Err(error) => {
            let _ = fs::remove_dir_all(&building);
            return Err(error);
        }
    };
    let target = packs_root.join(checked_id(&id)?);
    fs::rename(&building, &target).map_err(|source| PacksError::io("move", &building, source))?;
    Ok((manifest, target, staged))
}

fn copy_parts(
    archive_root: &Path,
    building: &Path,
    takes: &dyn Fn(i64, &str) -> bool,
    title: &str,
    id: &str,
    now: UtcSeconds,
) -> Result<(PackManifest, Vec<Staged>)> {
    let mut staged = Vec::new();
    let mut chats = Vec::new();
    let (mut records, mut bytes) = (0, 0);
    let mut months = BTreeSet::new();
    for folder in iter_chat_folders(archive_root)? {
        let state = match load_state(&folder) {
            Ok(Some(state)) => state,
            Ok(None) | Err(ChatsError::StateUnreadable { .. }) => continue,
            Err(error) => return Err(error.into()),
        };
        let parts: Vec<(String, PathBuf)> = list_parts(&folder)?
            .into_iter()
            .filter_map(|path| Some((month_of_part(&path)?, path)))
            .filter(|(month, _)| takes(state.chat_id, month))
            .collect();
        if parts.is_empty() {
            continue;
        }
        if has_unfinished_rewrite(&folder) {
            return Err(ChatsError::RewritePending { folder }.into());
        }
        let name = folder.file_name().map(PathBuf::from).unwrap_or_default();
        let target = building.join(ARCHIVE_DIR).join(&name);
        fs::create_dir_all(&target).map_err(|source| PacksError::io("create", &target, source))?;
        let mut chunks = std::collections::BTreeMap::new();
        for (month, path) in &parts {
            let file = path.file_name().map(PathBuf::from).unwrap_or_default();
            let copy = target.join(&file);
            fs::copy(path, &copy).map_err(|source| PacksError::io("copy", path, source))?;
            let info: ChunkInfo = scan_part(&copy)?;
            records += info.records;
            bytes += info.bytes;
            months.insert(month.clone());
            if let Some(key) = file.to_str().and_then(|n| n.strip_suffix(".jsonl")) {
                chunks.insert(key.to_string(), info);
            }
        }
        let last_id = chunks
            .values()
            .map(|chunk| chunk.last_id)
            .max()
            .unwrap_or(0);
        let pack_state = ChatState {
            phase: PAUSED.to_string(),
            last_id,
            floor_id: 0,
            floor_reason: None,
            chunks,
            updated_at: now,
            ..state.clone()
        };
        save_state(&target, &pack_state)?;
        chats.push(PackChat {
            chat_id: state.chat_id,
            title: state.title.clone(),
        });
        staged.push(Staged {
            folder,
            state,
            parts,
        });
    }
    let (Some(first), Some(last)) = (months.first(), months.last()) else {
        return Err(PacksError::Nothing(
            "no part of the selection exists".to_string(),
        ));
    };
    let since = month_start(first)
        .ok_or_else(|| PacksError::Manifest("a month is not a date".to_string()))?;
    let until = next_month(last)
        .and_then(|month| month_start(&month))
        .ok_or_else(|| PacksError::Manifest("a month is not a date".to_string()))?;
    let manifest = PackManifest {
        id: id.to_string(),
        title: title.to_string(),
        kind: KIND_TELEGRAM_ARCHIVE.to_string(),
        created_at: now,
        since,
        until,
        chats,
        records,
        bytes,
    };
    let path = building.join(MANIFEST_FILE);
    homedeck_chats::fileio::atomic_write(&path, manifest.to_toml().as_bytes())?;
    write_checksums(building)?;
    Ok((manifest, staged))
}

/// Copies whole months of the live archive into a new pack under `packs_root`. The archive is
/// only read. Media files are not copied.
pub fn create_pack(
    archive_root: &Path,
    packs_root: &Path,
    title: &str,
    selection: &PackSelection,
    now: UtcSeconds,
) -> Result<PackManifest> {
    selection.check()?;
    let (manifest, ..) = stage_pack(
        archive_root,
        packs_root,
        title,
        &|chat_id, month| selection.takes(chat_id, month),
        now,
    )?;
    Ok(manifest)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MoveOutReport {
    pub manifest: PackManifest,
    pub pack_dir: PathBuf,
    /// The parts that left the archive, as `(chat_id, part file)`.
    pub moved: Vec<(i64, String)>,
    /// The floor each chat holds now.
    pub floors: Vec<(i64, i64)>,
}

/// What [`move_out_period`] would take out of one chat.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MoveOutPreview {
    pub chat_id: i64,
    pub title: String,
    pub parts: usize,
    pub records: u64,
    pub bytes: u64,
}

/// What [`move_out_period`] would move, reading only. Chats with nothing before the month are
/// left out.
pub fn preview_move_out(
    archive_root: &Path,
    chats: &[i64],
    before_month: &str,
) -> Result<Vec<MoveOutPreview>> {
    if !is_month_key(before_month) {
        return Err(PacksError::Nothing(format!(
            "{before_month:?} is not a month like 2026-11"
        )));
    }
    let mut found = Vec::new();
    for folder in iter_chat_folders(archive_root)? {
        let state = match load_state(&folder) {
            Ok(Some(state)) => state,
            Ok(None) | Err(ChatsError::StateUnreadable { .. }) => continue,
            Err(error) => return Err(error.into()),
        };
        if !chats.is_empty() && !chats.contains(&state.chat_id) {
            continue;
        }
        let mut preview = MoveOutPreview {
            chat_id: state.chat_id,
            title: state.title.clone(),
            parts: 0,
            records: 0,
            bytes: 0,
        };
        for path in list_parts(&folder)? {
            if month_of_part(&path).is_none_or(|month| month.as_str() >= before_month) {
                continue;
            }
            let key = path
                .file_stem()
                .and_then(|name| name.to_str())
                .unwrap_or_default();
            let info = match state.chunks.get(key) {
                Some(info) => *info,
                None => scan_part(&path)?,
            };
            preview.parts += 1;
            preview.records += info.records;
            preview.bytes += fs::metadata(&path).map_or(info.bytes, |meta| meta.len());
        }
        if preview.parts > 0 {
            found.push(preview);
        }
    }
    Ok(found)
}

/// "Pack and remove": moves every month before `before_month` of the chosen chats out of the
/// live archive into a pack beside it.
///
/// The pack is copied and checked first; only then are the parts deleted, chat by chat, each
/// followed by its `state.json` with the floor raised to the first message that is left and
/// `floor_reason = "packed"`, so the collector does not fetch the moved history again. A crash
/// in between loses nothing: the pack is complete, and recovery raises the floor itself when it
/// finds parts missing. Each chat gets a line in `_trim_log.jsonl`. Media files stay where they
/// are.
pub fn move_out_period(
    lock: &ArchiveLock,
    title: &str,
    chats: &[i64],
    before_month: &str,
    now: UtcSeconds,
) -> Result<MoveOutReport> {
    if !is_month_key(before_month) {
        return Err(PacksError::Nothing(format!(
            "{before_month:?} is not a month like 2026-11"
        )));
    }
    let root = lock.root();
    let packs_root = packs_dir(root);
    fs::create_dir_all(&packs_root)
        .map_err(|source| PacksError::io("create", &packs_root, source))?;
    let (manifest, pack_dir, staged) = stage_pack(
        root,
        &packs_root,
        title,
        &|chat_id, month| (chats.is_empty() || chats.contains(&chat_id)) && month < before_month,
        now,
    )?;
    let report = verify_pack(&pack_dir)?;
    if !report.is_clean() {
        return Err(PacksError::Mismatch {
            changed: report.changed.len(),
            missing: report.missing.len(),
            unlisted: report.unlisted.len(),
        });
    }
    let mut moved = Vec::new();
    let mut floors = Vec::new();
    for chat in staged {
        let state_now = load_state(&chat.folder)?.unwrap_or_else(|| chat.state.clone());
        let mut remaining = state_now.chunks.clone();
        let (mut records, mut bytes, mut keys) = (0, 0, Vec::new());
        for (_, path) in &chat.parts {
            let Some(key) = path
                .file_name()
                .and_then(|n| n.to_str())
                .and_then(|n| n.strip_suffix(".jsonl"))
            else {
                continue;
            };
            let info = remaining.remove(key).unwrap_or_default();
            records += info.records;
            bytes += info.bytes;
            keys.push(key.to_string());
            unlink_file(path, false)?;
            moved.push((chat.state.chat_id, format!("{key}.jsonl")));
        }
        let left = list_parts(&chat.folder)?;
        let floor =
            first_message(&left, false)?.map_or(state_now.last_id, |message| message.msg_id);
        let floor_id = state_now.floor_id.max(floor);
        save_state(
            &chat.folder,
            &ChatState {
                chunks: remaining,
                floor_id,
                floor_reason: Some(FLOOR_REASON_PACKED.to_string()),
                updated_at: now,
                ..state_now
            },
        )?;
        floors.push((chat.state.chat_id, floor_id));
        let entry = TrimLogEntry {
            when: now,
            kind: FLOOR_REASON_PACKED,
            chat_id: chat.state.chat_id,
            pct: None,
            parts: keys,
            records,
            bytes,
            reason: FLOOR_REASON_PACKED,
        };
        append_line(&trim_log_path(root), entry.line().as_bytes())?;
    }
    Ok(MoveOutReport {
        manifest,
        pack_dir,
        moved,
        floors,
    })
}

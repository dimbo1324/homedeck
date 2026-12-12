//! Recovery on start: the JSONL files are the truth, `state.json` is a cache.
//!
//! A part whose size still matches its `state.json` entry is trusted without being opened,
//! so a normal start costs one `stat` per part instead of reading the whole archive.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::error::{ChatsError, Result};
use crate::fileio::{Fs, RealFs, unlink_file_with};
use crate::layout::list_parts;
use crate::month_commit::replay_commits;
use crate::reader::{first_message, newest_message_date, scan_part, strip};
use crate::state::{BackfillState, ChatState, ChunkInfo, later, load_state};
use crate::time::UtcSeconds;
use crate::writer::save_state_with;

pub const FLOOR_REASON_MANUAL_DELETE: &str = "manual_delete";
const TAIL_WINDOW: u64 = 64 * 1024;

pub fn recover_chat(
    folder: &Path,
    now: UtcSeconds,
    fallback_chat_id: Option<i64>,
    fallback_title: Option<&str>,
) -> Result<ChatState> {
    recover_chat_with(&RealFs, folder, now, fallback_chat_id, fallback_title)
}

/// Realigns `state.json` with the parts and saves it. `StateUnreadable` (state.json exists
/// but cannot be read now) is returned before anything on disk is touched.
pub fn recover_chat_with(
    fs: &impl Fs,
    folder: &Path,
    now: UtcSeconds,
    fallback_chat_id: Option<i64>,
    fallback_title: Option<&str>,
) -> Result<ChatState> {
    let state = load_state(folder)?;
    remove_stale_temporaries(fs, folder)?;
    let replayed: BTreeSet<String> = replay_commits(fs, folder)?.into_iter().collect();

    let parts = list_parts(folder)?;
    let mut repaired = BTreeSet::new();
    for path in &parts {
        if repair_tail(fs, path)? {
            repaired.insert(part_key_of(path));
        }
    }

    let trusted: BTreeMap<String, ChunkInfo> = state
        .iter()
        .flat_map(|state| &state.chunks)
        .filter(|(key, _)| {
            key.split_once('_')
                .is_none_or(|(month, _)| !replayed.contains(month))
        })
        .map(|(key, info)| (key.clone(), *info))
        .collect();
    let scanned = scan_parts(&parts, &trusted, &repaired)?;
    let min_file_id = scanned
        .values()
        .map(|info| info.first_id)
        .filter(|id| *id != 0)
        .min()
        .unwrap_or(0);
    let max_file_id = scanned.values().map(|info| info.last_id).max().unwrap_or(0);

    let mut state = match state {
        Some(state) => {
            let missing = state.chunks.keys().any(|key| !scanned.contains_key(key));
            if missing {
                ChatState {
                    floor_id: state.floor_id.max(min_file_id),
                    floor_reason: Some(FLOOR_REASON_MANUAL_DELETE.to_string()),
                    ..state
                }
            } else {
                state
            }
        }
        None => rebuilt_state(
            folder,
            &parts,
            min_file_id,
            now,
            fallback_chat_id,
            fallback_title,
        )?,
    };

    let last_id = state.last_id.max(max_file_id);
    if !state.chunks.is_empty() && scanned.is_empty() {
        state.floor_id = state.floor_id.max(last_id);
        state.floor_reason = Some(FLOOR_REASON_MANUAL_DELETE.to_string());
    }
    let mut newest_date = state.newest_date;
    if newest_date.is_none() || max_file_id > state.last_id {
        newest_date = later(newest_date, newest_message_date(&parts));
    }
    let state = ChatState {
        last_id,
        chunks: scanned,
        newest_date,
        updated_at: now,
        ..state
    };
    save_state_with(fs, folder, &state)?;
    Ok(state)
}

fn rebuilt_state(
    folder: &Path,
    parts: &[PathBuf],
    min_file_id: i64,
    now: UtcSeconds,
    fallback_chat_id: Option<i64>,
    fallback_title: Option<&str>,
) -> Result<ChatState> {
    let chat_id = match first_message(parts, false)? {
        Some(message) => message.chat_id,
        None => fallback_chat_id.ok_or_else(|| ChatsError::NoChatId {
            folder: folder.to_path_buf(),
        })?,
    };
    let folder_name = folder
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let title = fallback_title.map_or(folder_name, str::to_string);
    let mut state = ChatState::new(chat_id, &title, None, now);
    state.phase = "recover".to_string();
    state.floor_id = min_file_id;
    state.backfill = BackfillState::default();
    Ok(state)
}

fn part_key_of(path: &Path) -> String {
    path.file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn scan_parts(
    parts: &[PathBuf],
    known: &BTreeMap<String, ChunkInfo>,
    repaired: &BTreeSet<String>,
) -> Result<BTreeMap<String, ChunkInfo>> {
    let mut scanned = BTreeMap::new();
    for path in parts {
        let key = part_key_of(path);
        let size = fs::metadata(path)
            .map_err(|error| ChatsError::io("inspect", path, error))?
            .len();
        let info = match known.get(&key) {
            Some(cached) if !repaired.contains(&key) && cached.bytes == size => *cached,
            _ => scan_part(path)?,
        };
        scanned.insert(key, info);
    }
    Ok(scanned)
}

fn remove_stale_temporaries(fs: &impl Fs, folder: &Path) -> Result<()> {
    let Ok(entries) = fs::read_dir(folder) else {
        return Ok(());
    };
    for entry in entries {
        let entry = entry.map_err(|error| ChatsError::io("list", folder, error))?;
        let name = entry.file_name().to_string_lossy().into_owned();
        let is_dir = entry.file_type().is_ok_and(|kind| kind.is_dir());
        if !is_dir && name.len() > 4 && name.starts_with('.') && name.ends_with(".tmp") {
            // A temporary file that is locked right now goes at the next start.
            let _ = unlink_file_with(fs, &entry.path(), true);
        }
    }
    Ok(())
}

/// A last line that is a JSON object is kept even if this version does not know its kind;
/// anything else at the end of a part is a cut write.
fn is_json_object(raw: &[u8]) -> bool {
    std::str::from_utf8(raw)
        .ok()
        .and_then(|text| serde_json::from_str::<Value>(text).ok())
        .is_some_and(|value| value.is_object())
}

/// Start offset and bytes of a window that holds the whole last line.
fn read_tail(path: &Path, size: u64) -> Result<(u64, Vec<u8>)> {
    let io_error = |error| ChatsError::io("read", path, error);
    let mut file = File::open(path).map_err(io_error)?;
    let mut window = TAIL_WINDOW;
    loop {
        let start = size.saturating_sub(window);
        file.seek(SeekFrom::Start(start)).map_err(io_error)?;
        let mut data = Vec::new();
        Read::by_ref(&mut file)
            .take(size - start)
            .read_to_end(&mut data)
            .map_err(io_error)?;
        let body = data.strip_suffix(b"\n").unwrap_or(&data);
        if start == 0 || body.contains(&b'\n') {
            return Ok((start, data));
        }
        window *= 2;
    }
}

/// Cuts a broken last line; a valid last line missing its newline gets one. Only the end of
/// the part is read, and the part is never rewritten as a whole.
fn repair_tail(fs: &impl Fs, path: &Path) -> Result<bool> {
    let size = fs::metadata(path)
        .map_err(|error| ChatsError::io("inspect", path, error))?
        .len();
    if size == 0 {
        return Ok(false);
    }
    let (start, data) = read_tail(path, size)?;
    let ends_with_newline = data.ends_with(b"\n");
    let body = data.strip_suffix(b"\n").unwrap_or(&data);
    let cut = body
        .iter()
        .rposition(|b| *b == b'\n')
        .map_or(0, |at| at + 1);
    let last = strip(&body[cut..]);
    let keep_last = last.is_empty() || is_json_object(last);
    if keep_last && ends_with_newline {
        return Ok(false);
    }
    if keep_last {
        fs.append(path, b"\n")
            .map_err(|error| ChatsError::io("repair", path, error))?;
    } else {
        fs.truncate(path, start + cut as u64)
            .map_err(|error| ChatsError::io("repair", path, error))?;
    }
    Ok(true)
}

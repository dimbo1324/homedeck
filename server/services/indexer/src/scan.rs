//! Looking at the archive: chat folders, their `state.json`, their parts. Blocking calls.

use std::fs;
use std::path::{Path, PathBuf};

use homedeck_chats::ChatState;
use homedeck_chats::layout::{JOURNAL_SUFFIX, PART_EXTENSION, parse_part_name};
use homedeck_chats::state::scan_chat_folders;
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};

use crate::error::Result;

#[derive(Debug, Clone)]
pub(crate) struct ChatSnapshot {
    pub(crate) folder: PathBuf,
    pub(crate) folder_name: String,
    pub(crate) state: ChatState,
    pub(crate) state_hash: String,
}

#[derive(Debug, Default)]
pub(crate) struct Scan {
    pub(crate) chats: Vec<ChatSnapshot>,
    /// Folders whose `state.json` cannot be read right now; they are left alone.
    pub(crate) unreadable: usize,
}

/// What matters in a state for noticing a change: names and the parts' accounting. Fields
/// that change on every save (`updated_at`, `last_recheck_at`) are left out.
pub(crate) fn state_hash(state: &ChatState) -> String {
    let mut hasher = Sha256::new();
    hasher.update(state.title.as_bytes());
    hasher.update([0]);
    hasher.update(state.username.as_deref().unwrap_or("").as_bytes());
    for (key, chunk) in &state.chunks {
        hasher.update(
            format!(
                "|{key}:{}:{}:{}:{}",
                chunk.records, chunk.first_id, chunk.last_id, chunk.bytes
            )
            .as_bytes(),
        );
    }
    hex::encode(hasher.finalize())
}

pub(crate) fn chunks_json(state: &ChatState) -> Value {
    let mut map = Map::new();
    for (key, chunk) in &state.chunks {
        map.insert(
            key.clone(),
            json!({
                "records": chunk.records,
                "first_id": chunk.first_id,
                "last_id": chunk.last_id,
                "bytes": chunk.bytes,
            }),
        );
    }
    Value::Object(map)
}

pub(crate) fn scan(root: &Path) -> Result<Scan> {
    let found = scan_chat_folders(root)?.one_per_chat();
    let chats = found
        .chats
        .into_iter()
        .map(|chat| ChatSnapshot {
            folder_name: chat
                .folder
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default(),
            state_hash: state_hash(&chat.state),
            folder: chat.folder,
            state: chat.state,
        })
        .collect();
    Ok(Scan {
        chats,
        unreadable: found.unreadable.len(),
    })
}

#[derive(Debug, Clone)]
pub(crate) struct PartFile {
    /// `2026-11_001.jsonl`, the key of `archive_progress`.
    pub(crate) name: String,
    /// `2026-11_001`, the key of `state.json` and of `messages.archive_part`.
    pub(crate) key: String,
    pub(crate) path: PathBuf,
    pub(crate) size: u64,
}

pub(crate) enum Listing {
    Ready(Vec<PartFile>),
    /// A month is being rewritten (a commit journal exists): wait for the next pass.
    Rewriting,
}

/// The parts of a chat folder in name order. A link named like a part is not a part (I7).
pub(crate) fn list_parts(folder: &Path) -> std::io::Result<Listing> {
    let mut parts = Vec::new();
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.ends_with(JOURNAL_SUFFIX) {
            return Ok(Listing::Rewriting);
        }
        if parse_part_name(&name).is_none() || !entry.file_type()?.is_file() {
            continue;
        }
        let size = fs::metadata(entry.path())?.len();
        let key = name
            .strip_suffix(PART_EXTENSION)
            .unwrap_or(&name)
            .to_string();
        parts.push(PartFile {
            name,
            key,
            path: entry.path(),
            size,
        });
    }
    parts.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(Listing::Ready(parts))
}

/// `2026-11_001.jsonl` to `2026-11`.
pub(crate) fn month_of(part_name: &str) -> Option<&str> {
    parse_part_name(part_name).map(|(month, _)| month)
}

#[cfg(test)]
mod tests;

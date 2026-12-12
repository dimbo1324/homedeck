//! On-disk layout of the archive root: chat folders, part names, the service files.

use std::fs;
use std::path::{Path, PathBuf};

use crate::error::{ChatsError, Result};
use crate::state::load_state;

/// The highest part number of one month; a month that needs more is an error, never a wrap.
pub const MAX_PART_NUMBER: u16 = 999;

pub const STATE_FILE: &str = "state.json";
pub const SERVICE_PREFIX: char = '_';
pub const MEDIA_DIR: &str = "media";
pub const PART_EXTENSION: &str = ".jsonl";
pub const LOCK_FILE: &str = "_homedeck.lock";
pub const TRIM_LOG_FILE: &str = "_trim_log.jsonl";
pub const UNROUTED_DELETES_FILE: &str = "_unrouted_deletes.jsonl";
pub const EXPORTS_DIR: &str = "_exports";
pub const PACKS_DIR: &str = "_packs";
pub const JOURNAL_SUFFIX: &str = ".commit.json";
pub const STAGED_SUFFIX: &str = ".new";

/// `slug` comes from `textnorm::slugify`.
pub fn chat_folder_name(slug: &str, chat_id: i64) -> String {
    format!("{slug}_{chat_id}")
}

pub fn part_file_name(month: &str, part: u16) -> String {
    format!("{month}_{part:03}{PART_EXTENSION}")
}

pub fn part_key(month: &str, part: u16) -> String {
    format!("{month}_{part:03}")
}

/// `.2026-11.commit.json`, the journal of a month being rewritten.
pub fn journal_file_name(month: &str) -> String {
    format!(".{month}{JOURNAL_SUFFIX}")
}

/// `.2026-11_001.jsonl.new`, a prepared replacement of a part.
pub fn staged_file_name(part_name: &str) -> String {
    format!(".{part_name}{STAGED_SUFFIX}")
}

pub fn state_path(folder: &Path) -> PathBuf {
    folder.join(STATE_FILE)
}

pub fn lock_path(root: &Path) -> PathBuf {
    root.join(LOCK_FILE)
}

pub fn trim_log_path(root: &Path) -> PathBuf {
    root.join(TRIM_LOG_FILE)
}

pub fn unrouted_deletes_path(root: &Path) -> PathBuf {
    root.join(UNROUTED_DELETES_FILE)
}

pub fn exports_dir(root: &Path) -> PathBuf {
    root.join(EXPORTS_DIR)
}

pub fn packs_dir(root: &Path) -> PathBuf {
    root.join(PACKS_DIR)
}

pub fn is_month_key(text: &str) -> bool {
    let bytes = text.as_bytes();
    bytes.len() == 7
        && bytes[..4].iter().all(u8::is_ascii_digit)
        && bytes[4] == b'-'
        && matches!(&bytes[5..], [b'0', b'1'..=b'9'] | [b'1', b'0'..=b'2'])
}

/// `2026-11_002.jsonl` to `("2026-11", 2)`. Month `01` to `12`, part `001` to `999`.
pub fn parse_part_name(name: &str) -> Option<(&str, u16)> {
    parse_part_key(name.strip_suffix(PART_EXTENSION)?)
}

/// `2026-11_002` to `("2026-11", 2)`.
pub fn parse_part_key(key: &str) -> Option<(&str, u16)> {
    let (month, number) = key.split_once('_')?;
    if !is_month_key(month) || number.len() != 3 || !number.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let part: u16 = number.parse().ok()?;
    (part != 0).then_some((month, part))
}

fn read_dir_sorted(
    folder: &Path,
    keep: impl Fn(&fs::FileType, &str) -> bool,
) -> Result<Vec<PathBuf>> {
    if !folder.is_dir() {
        return Ok(Vec::new());
    }
    let entries = fs::read_dir(folder).map_err(|error| ChatsError::io("list", folder, error))?;
    let mut found = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|error| ChatsError::io("list", folder, error))?;
        let name = entry.file_name().to_string_lossy().into_owned();
        let file_type = entry
            .file_type()
            .map_err(|error| ChatsError::io("inspect", &entry.path(), error))?;
        if keep(&file_type, &name) {
            found.push((name, entry.path()));
        }
    }
    found.sort_by(|left, right| left.0.cmp(&right.0));
    Ok(found.into_iter().map(|(_, path)| path).collect())
}

/// The part files of a chat folder, oldest first. A link named like a part is not a part.
pub fn list_parts(folder: &Path) -> Result<Vec<PathBuf>> {
    read_dir_sorted(folder, |file_type, name| {
        file_type.is_file() && parse_part_name(name).is_some()
    })
}

/// The chat folders of the root in name order. Names beginning with `_` are service files,
/// and a link to a folder is not followed (I7), so it is not a chat folder either.
pub fn iter_chat_folders(root: &Path) -> Result<Vec<PathBuf>> {
    read_dir_sorted(root, |file_type, name| {
        file_type.is_dir() && !name.starts_with(SERVICE_PREFIX)
    })
}

/// The folder whose `state.json` names `chat_id`; else the first folder ending in
/// `_<chat_id>` whose state is missing, broken or unreadable right now.
pub fn find_chat_folder(root: &Path, chat_id: i64) -> Result<Option<PathBuf>> {
    let suffix = format!("_{chat_id}");
    let mut fallback: Option<PathBuf> = None;
    for folder in iter_chat_folders(root)? {
        let state = match load_state(&folder) {
            Ok(state) => state,
            Err(ChatsError::StateUnreadable { .. }) => None,
            Err(error) => return Err(error),
        };
        match state {
            None => {
                let ends_with_id = folder
                    .file_name()
                    .is_some_and(|name| name.to_string_lossy().ends_with(&suffix));
                if fallback.is_none() && ends_with_id {
                    fallback = Some(folder);
                }
            }
            Some(state) if state.chat_id == chat_id => return Ok(Some(folder)),
            Some(_) => {}
        }
    }
    Ok(fallback)
}

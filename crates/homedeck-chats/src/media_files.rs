//! Names of saved media: `media/<YYYY-MM>/<msg_id>[_<n>]<ext>`.
//!
//! The name starts with the message id, because a trim deletes the media of the messages it
//! removes. A file keeps its extension only when that is harmless for its media type;
//! anything else gets `.bin` appended, so a double click never runs it.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use crate::error::{ChatsError, Result};
use crate::layout::MEDIA_DIR;

pub const NEUTRAL_SUFFIX: &str = ".bin";

const PICTURES: &[&str] = &[".jpg", ".jpeg", ".png", ".webp"];
const SOUNDS: &[&str] = &[".ogg", ".oga", ".opus", ".mp3", ".m4a", ".flac", ".wav"];
const MOVIES: &[&str] = &[".mp4", ".mov", ".webm", ".mkv"];
const STICKERS: &[&str] = &[".webp", ".webm", ".tgs"];
const PAPERS: &[&str] = &[
    ".pdf", ".txt", ".csv", ".zip", ".docx", ".xlsx", ".pptx", ".odt", ".ods",
];

fn safe_sets(media_type: &str) -> &'static [&'static [&'static str]] {
    match media_type {
        "photo" => &[PICTURES],
        "sticker" => &[STICKERS],
        "voice" | "audio" => &[SOUNDS],
        "video_note" | "video" => &[MOVIES],
        "document" => &[PICTURES, SOUNDS, MOVIES, PAPERS],
        _ => &[],
    }
}

/// `suffix` (with its dot) when it is harmless for `media_type`, else with `.bin` appended.
pub fn safe_suffix(suffix: &str, media_type: &str) -> String {
    let lowered = suffix.to_lowercase();
    let safe = suffix.is_empty()
        || lowered == NEUTRAL_SUFFIX
        || safe_sets(media_type)
            .iter()
            .any(|set| set.contains(&lowered.as_str()));
    if safe {
        suffix.to_string()
    } else {
        format!("{suffix}{NEUTRAL_SUFFIX}")
    }
}

pub fn media_month_dir(folder: &Path, month: &str) -> PathBuf {
    folder.join(MEDIA_DIR).join(month)
}

pub fn media_file_name(msg_id: i64, suffix: &str, number: u32) -> String {
    match number {
        0 => format!("{msg_id}{suffix}"),
        _ => format!("{msg_id}_{number}{suffix}"),
    }
}

/// The message id a media file name starts with; `None` for a foreign file.
pub fn media_msg_id(name: &str) -> Option<i64> {
    let digits = name.split('.').next()?.split('_').next()?;
    if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    digits.parse().ok()
}

/// The first free name for a medium of `msg_id` in `month_dir`.
pub fn unique_media_path(month_dir: &Path, msg_id: i64, suffix: &str, media_type: &str) -> PathBuf {
    let suffix = safe_suffix(suffix, media_type);
    let mut number = 0;
    loop {
        let candidate = month_dir.join(media_file_name(msg_id, &suffix, number));
        if fs::symlink_metadata(&candidate).is_err() {
            return candidate;
        }
        number += 1;
    }
}

/// Windows: attaches the Internet zone, so Explorer warns before opening the file. An error
/// is a warning for the caller, since FAT and network volumes have no such streams. A no-op
/// on other systems.
pub fn mark_downloaded(path: &Path) -> Result<()> {
    #[cfg(windows)]
    {
        let mut stream = path.as_os_str().to_os_string();
        stream.push(":Zone.Identifier");
        fs::write(PathBuf::from(stream), b"[ZoneTransfer]\r\nZoneId=3\r\n")
            .map_err(|error| ChatsError::io("mark as downloaded", path, error))?;
    }
    #[cfg(not(windows))]
    let _ = path;
    Ok(())
}

/// The files of one media month, links left out. A folder that is itself a link is not
/// entered (I7).
pub fn list_media(folder: &Path, month: &str) -> Result<Vec<PathBuf>> {
    let month_dir = media_month_dir(folder, month);
    let is_dir = |path: &Path| fs::symlink_metadata(path).is_ok_and(|meta| meta.is_dir());
    if !is_dir(&folder.join(MEDIA_DIR)) || !is_dir(&month_dir) {
        return Ok(Vec::new());
    }
    let mut found = Vec::new();
    let entries =
        fs::read_dir(&month_dir).map_err(|error| ChatsError::io("list", &month_dir, error))?;
    for entry in entries {
        let entry = entry.map_err(|error| ChatsError::io("list", &month_dir, error))?;
        if entry.file_type().is_ok_and(|kind| kind.is_file()) {
            found.push(entry.path());
        }
    }
    found.sort();
    Ok(found)
}

/// Deletes the media of `msg_ids` in one month, then the month's folder when it is empty.
/// Returns the files that could not be deleted: a busy picture must not stop a trim.
pub fn delete_media(folder: &Path, month: &str, msg_ids: &BTreeSet<i64>) -> Result<Vec<PathBuf>> {
    let mut kept = Vec::new();
    if msg_ids.is_empty() {
        return Ok(kept);
    }
    for path in list_media(folder, month)? {
        let wanted = path
            .file_name()
            .and_then(|name| media_msg_id(&name.to_string_lossy()))
            .is_some_and(|id| msg_ids.contains(&id));
        if wanted && fs::remove_file(&path).is_err() {
            kept.push(path);
        }
    }
    // Fails while anything is left inside, which is exactly when the folder has to stay.
    let _ = fs::remove_dir(media_month_dir(folder, month));
    Ok(kept)
}

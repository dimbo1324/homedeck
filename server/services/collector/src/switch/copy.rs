//! Copying one chat's recent months into the new part, and describing what a folder holds.
//! Nothing here logs: a chat folder's name is its title.

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use homedeck_chats::layout::{PART_EXTENSION, list_parts, parse_part_name};
use homedeck_chats::reader::{first_message, newest_message_date, scan_part};
use homedeck_chats::state::{ChatState, ChunkInfo, save_state};
use jiff::Timestamp;
use server_common::storage::ChatSpan;

use super::SwitchError;

const SECONDS_PER_DAY: i64 = 86_400;
const COPY_SUFFIX: &str = ".switch.tmp";

#[derive(Debug, Default)]
pub(super) struct CopiedChat {
    pub(super) files: u64,
    pub(super) bytes: u64,
    pub(super) span: Option<ChatSpan>,
}

/// `YYYY-MM` of the oldest month the daily recheck still looks at, as the collector reckons it.
pub(super) fn first_month(now: Timestamp, days: u32) -> String {
    homedeck_chats::UtcSeconds(now.as_second() - i64::from(days) * SECONDS_PER_DAY).month_key()
}

fn io_error(error: &io::Error) -> SwitchError {
    SwitchError::Io(format!("{:?}", error.kind()))
}

fn chats_error(error: &homedeck_chats::ChatsError) -> SwitchError {
    match error {
        homedeck_chats::ChatsError::Io { source, .. } => io_error(source),
        _ => SwitchError::Io("archive".to_string()),
    }
}

/// A copy of `source` at `target` that a reader sees whole or not at all: bytes go to a
/// hidden file beside the target, are synced, and are renamed over it.
fn copy_file(source: &Path, target: &Path) -> Result<u64, SwitchError> {
    let meta = fs::symlink_metadata(source).map_err(|error| io_error(&error))?;
    if !meta.is_file() {
        return Err(SwitchError::Io("not a plain file".to_string()));
    }
    let name = target
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let temp = target.with_file_name(format!(".{name}{COPY_SUFFIX}"));
    let outcome = (|| {
        let copied = fs::copy(source, &temp)?;
        fs::OpenOptions::new().write(true).open(&temp)?.sync_all()?;
        if copied != meta.len() {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "the copy is shorter than its source",
            ));
        }
        fs::rename(&temp, target)?;
        Ok(copied)
    })();
    outcome.map_err(|error| {
        let _ = fs::remove_file(&temp);
        io_error(&error)
    })
}

/// Copies the parts of the months from `first_month` on into `<target_root>/<folder name>`
/// and writes `state.json` there: the source's state with `chunks` naming only the copied
/// files. Every other field, `last_id` and `floor_id` and the history download among them,
/// is carried over as it is.
pub(super) fn copy_chat(
    folder: &Path,
    state: &ChatState,
    target_root: &Path,
    first_month: &str,
) -> Result<CopiedChat, SwitchError> {
    let name = folder
        .file_name()
        .ok_or_else(|| SwitchError::Io("a chat folder without a name".to_string()))?;
    let target = target_root.join(name);
    fs::create_dir_all(&target).map_err(|error| io_error(&error))?;

    let mut copied = CopiedChat::default();
    let mut chunks: BTreeMap<String, ChunkInfo> = BTreeMap::new();
    for path in list_parts(folder).map_err(|error| chats_error(&error))? {
        let file_name = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        let Some((month, _)) = parse_part_name(&file_name) else {
            continue;
        };
        if month < first_month {
            continue;
        }
        let target_file = target.join(&file_name);
        let size = copy_file(&path, &target_file)?;
        let key = file_name
            .strip_suffix(PART_EXTENSION)
            .unwrap_or(&file_name)
            .to_string();
        let info = match state.chunks.get(&key) {
            Some(known) if known.bytes == size => *known,
            _ => scan_part(&target_file).map_err(|error| chats_error(&error))?,
        };
        chunks.insert(key, info);
        copied.files += 1;
        copied.bytes += size;
    }

    let carried = ChatState {
        chunks,
        ..state.clone()
    };
    save_state(&target, &carried).map_err(|error| chats_error(&error))?;
    copied.span = span_of(&target, &carried.chunks);
    Ok(copied)
}

fn instant(at: homedeck_chats::UtcSeconds) -> Option<Timestamp> {
    Timestamp::from_second(at.0).ok()
}

/// What a folder holds, from its state and the ends of its parts: ids and dates only.
pub(super) fn span_of(folder: &Path, chunks: &BTreeMap<String, ChunkInfo>) -> Option<ChatSpan> {
    let first_id = chunks
        .values()
        .map(|chunk| chunk.first_id)
        .filter(|id| *id != 0)
        .min()?;
    let last_id = chunks.values().map(|chunk| chunk.last_id).max()?;
    let paths: Vec<PathBuf> = chunks
        .keys()
        .map(|key| folder.join(format!("{key}{PART_EXTENSION}")))
        .collect();
    let first_date = first_message(&paths, true)
        .ok()
        .flatten()
        .and_then(|message| instant(message.date));
    let last_date = newest_message_date(&paths).and_then(instant);
    Some(ChatSpan {
        first_id,
        last_id,
        first_date,
        last_date,
    })
}

//! `hdctl storage join --to <folder>`: one ordinary archive out of every part. For every chat,
//! month by month, the records of all parts in part order, the later record of the same message
//! winning; media files copied; `state.json` rebuilt by `homedeck-chats`. The parts are only read.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs;
use std::path::{Path, PathBuf};

use homedeck_chats::fileio::atomic_write;
use homedeck_chats::layout::{MEDIA_DIR, list_parts, parse_part_name, part_file_name};
use homedeck_chats::media_files::list_media;
use homedeck_chats::recover::recover_chat;
use homedeck_chats::state::{ChatState, save_state, scan_chat_folders};
use server_common::env::DataPaths;
use server_common::storage::{Kind, Storage};

use crate::args::StorageJoinArgs;
use crate::error::CliError;

/// A part file of the result stays below this, so no single write is huge.
const CHUNK_BYTES: usize = 32 * 1024 * 1024;

#[derive(Debug, Default)]
pub(crate) struct Report {
    pub(crate) parts: Vec<u32>,
    pub(crate) chats: usize,
    pub(crate) months: usize,
    pub(crate) records: u64,
    pub(crate) media_files: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum Key {
    Message(i64),
    Line(Vec<u8>),
}

fn key_of(line: &[u8]) -> Key {
    let message = serde_json::from_slice::<serde_json::Value>(line)
        .ok()
        .filter(|value| value["kind"] == "message")
        .and_then(|value| value["msg_id"].as_i64());
    message.map_or_else(|| Key::Line(line.to_vec()), Key::Message)
}

/// Where a chat is in one part: the folder and its state.
struct Located {
    folder: PathBuf,
    state: Option<ChatState>,
}

pub(crate) fn run(args: &StorageJoinArgs) -> Result<Report, CliError> {
    let paths = DataPaths::from_env();
    if !paths.archive.is_dir() {
        return Err(CliError::usage(
            "there is no archive folder here: the parts are mounted in the containers, so run \
             docker compose exec control-api hdctl storage join --to /data/exports/joined",
        ));
    }
    let storage = Storage::load(&paths).map_err(|error| {
        CliError::other(format!("the storage registry cannot be used: {error}"))
    })?;
    run_over(&storage, args)
}

pub(crate) fn run_over(storage: &Storage, args: &StorageJoinArgs) -> Result<Report, CliError> {
    let away = storage.offline_parts();
    if !away.is_empty() && !args.allow_missing {
        return Err(CliError::usage(format!(
            "part(s) {} are not online, so their months would be missing; \
             bring the disk back or pass --allow-missing",
            away.iter()
                .map(u32::to_string)
                .collect::<Vec<_>>()
                .join(", ")
        )));
    }
    let parts = storage.online_dirs(Kind::Archive);
    empty_target(&args.to, &parts)?;

    let mut chats: BTreeMap<i64, BTreeMap<u32, Located>> = BTreeMap::new();
    for (number, dir) in &parts {
        let scanned = scan_chat_folders(dir)
            .map_err(|error| CliError::other(format!("part {number} cannot be read: {error}")))?
            .one_per_chat();
        for chat in scanned.chats {
            chats.entry(chat.state.chat_id).or_default().insert(
                *number,
                Located {
                    folder: chat.folder,
                    state: Some(chat.state),
                },
            );
        }
    }

    let mut report = Report {
        parts: parts.iter().map(|(number, _)| *number).collect(),
        ..Report::default()
    };
    fs::create_dir_all(&args.to).map_err(CliError::other)?;
    for (chat_id, found) in &chats {
        join_chat(*chat_id, found, &args.to, &mut report)?;
        report.chats += 1;
    }
    Ok(report)
}

fn empty_target(target: &Path, parts: &[(u32, PathBuf)]) -> Result<(), CliError> {
    if target.exists() {
        let mut entries = fs::read_dir(target).map_err(CliError::other)?;
        if entries.next().is_some() {
            return Err(CliError::usage(
                "--to must be a folder that does not exist or is empty",
            ));
        }
    }
    let absolute = std::path::absolute(target).map_err(CliError::other)?;
    for (number, dir) in parts {
        let part = std::path::absolute(dir).map_err(CliError::other)?;
        if absolute.starts_with(&part) || part.starts_with(&absolute) {
            return Err(CliError::usage(format!(
                "--to must not be inside part {number} or contain it"
            )));
        }
    }
    Ok(())
}

fn join_chat(
    chat_id: i64,
    found: &BTreeMap<u32, Located>,
    target_root: &Path,
    report: &mut Report,
) -> Result<(), CliError> {
    let Some(newest) = found.values().next_back() else {
        return Ok(());
    };
    let name = newest
        .folder
        .file_name()
        .ok_or_else(|| CliError::other("a chat folder without a name"))?;
    let target = target_root.join(name);
    fs::create_dir_all(&target).map_err(CliError::other)?;

    let mut months: BTreeSet<String> = BTreeSet::new();
    for located in found.values() {
        for path in list_parts(&located.folder).map_err(CliError::other)? {
            if let Some((month, _)) = path
                .file_name()
                .and_then(|name| name.to_str())
                .and_then(parse_part_name)
            {
                months.insert(month.to_string());
            }
        }
    }
    for month in &months {
        report.records += write_month(found, month, &target)?;
        report.media_files += copy_media(found, month, &target)?;
        report.months += 1;
    }

    let title = newest.state.as_ref().map(|state| state.title.clone());
    if let Some(state) = newest.state.clone() {
        let carried = ChatState {
            chunks: BTreeMap::new(),
            ..state
        };
        save_state(&target, &carried).map_err(CliError::other)?;
    }
    let now = homedeck_chats::UtcSeconds(jiff::Timestamp::now().as_second());
    recover_chat(&target, now, Some(chat_id), title.as_deref()).map_err(CliError::other)?;
    Ok(())
}

/// The lines of one month from every part in part order; a message seen again replaces the
/// earlier one where it stood, and any other line is kept once.
fn write_month(
    found: &BTreeMap<u32, Located>,
    month: &str,
    target: &Path,
) -> Result<u64, CliError> {
    let mut lines: Vec<Vec<u8>> = Vec::new();
    let mut seen: HashMap<Key, usize> = HashMap::new();
    for located in found.values() {
        for path in list_parts(&located.folder).map_err(CliError::other)? {
            let in_month = path
                .file_name()
                .and_then(|name| name.to_str())
                .and_then(parse_part_name)
                .is_some_and(|(found_month, _)| found_month == month);
            if !in_month {
                continue;
            }
            let bytes = fs::read(&path).map_err(CliError::other)?;
            for line in bytes.split(|byte| *byte == b'\n') {
                if line.iter().all(u8::is_ascii_whitespace) {
                    continue;
                }
                match seen.entry(key_of(line)) {
                    std::collections::hash_map::Entry::Occupied(slot) => {
                        lines[*slot.get()] = line.to_vec();
                    }
                    std::collections::hash_map::Entry::Vacant(slot) => {
                        slot.insert(lines.len());
                        lines.push(line.to_vec());
                    }
                }
            }
        }
    }
    let total = u64::try_from(lines.len()).unwrap_or(u64::MAX);
    let mut number: u16 = 1;
    let mut buffer: Vec<u8> = Vec::new();
    for line in lines {
        if !buffer.is_empty() && buffer.len() + line.len() + 1 > CHUNK_BYTES {
            flush(target, month, number, &buffer)?;
            number += 1;
            buffer.clear();
        }
        buffer.extend_from_slice(&line);
        buffer.push(b'\n');
    }
    if !buffer.is_empty() {
        flush(target, month, number, &buffer)?;
    }
    Ok(total)
}

fn flush(target: &Path, month: &str, number: u16, bytes: &[u8]) -> Result<(), CliError> {
    atomic_write(&target.join(part_file_name(month, number)), bytes).map_err(CliError::other)
}

/// The media files of one month, later parts over earlier ones. A link is never followed:
/// `list_media` leaves it out.
fn copy_media(found: &BTreeMap<u32, Located>, month: &str, target: &Path) -> Result<u64, CliError> {
    let mut copied: BTreeSet<String> = BTreeSet::new();
    for located in found.values() {
        for path in list_media(&located.folder, month).map_err(CliError::other)? {
            let Some(name) = path.file_name() else {
                continue;
            };
            let folder = target.join(MEDIA_DIR).join(month);
            fs::create_dir_all(&folder).map_err(CliError::other)?;
            fs::copy(&path, folder.join(name)).map_err(CliError::other)?;
            copied.insert(name.to_string_lossy().into_owned());
        }
    }
    Ok(u64::try_from(copied.len()).unwrap_or(u64::MAX))
}

#[cfg(test)]
mod tests;

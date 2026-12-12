//! The demo archive: three chats of invented messages, written through the crate's own
//! writer so that it is an archive like any other. Nothing here is a real person, number or
//! message; the senders are made-up names and the links point at `example.org`.
//!
//! Dates are counted back from the moment passed in, so "last week" and "yesterday" find
//! something whenever the demo is made, and the same moment gives the same bytes. The texts
//! live in `phrases.txt` with every non-ASCII letter written as `\u{...}`.

use std::fs;
use std::path::{Path, PathBuf};

use crate::error::{ChatsError, Result};
use crate::fileio::atomic_write;
use crate::layout::{LOCK_FILE, chat_folder_name};
use crate::lock::ArchiveLock;
use crate::record::{DeleteRecord, EditRecord, MediaInfo, MessageRecord, Record};
use crate::state::Phase;
use crate::store::ChatStore;
use crate::textnorm::slugify;
use crate::time::UtcSeconds;
use crate::writer::FixedClock;

mod script;

use script::{Script, scripts};

pub const MARKER_FILE: &str = "_demo.json";
/// An archive older than this is made again, so that its newest messages are recent.
pub const STALE_AFTER_SECS: i64 = 12 * 3600;
const MESSAGES_PER_CHAT: usize = 130;
const EVERY_DAY_FOR: i64 = 21;
const SPREAD_DAYS: u64 = 130;
const DAY: i64 = 86_400;
const MAX_CHUNK_BYTES: u64 = 20 * 1024 * 1024;
const FIRST_SENDER_ID: i64 = 900_000_001;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DemoReport {
    pub chats: usize,
    pub records: u64,
}

struct Rng(u64);

impl Rng {
    fn new(seed: i64) -> Self {
        Self(seed.unsigned_abs().wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }

    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, limit: u64) -> u64 {
        self.next() % limit.max(1)
    }
}

fn marker_time(root: &Path) -> Option<i64> {
    let bytes = fs::read(root.join(MARKER_FILE)).ok()?;
    let value: serde_json::Value = serde_json::from_slice(&bytes).ok()?;
    value.get("generated_at")?.as_i64()
}

/// Whether `root` holds a demo archive made recently enough to keep.
pub fn is_current(root: &Path, now: UtcSeconds) -> bool {
    marker_time(root).is_some_and(|made| (0..STALE_AFTER_SECS).contains(&(now.0 - made)))
}

/// Makes the demo archive when there is none or it is stale; `true` when it was written.
pub fn ensure_demo_archive(root: &Path, now: UtcSeconds) -> Result<bool> {
    if is_current(root, now) {
        return Ok(false);
    }
    write_demo_archive(root, now)?;
    Ok(true)
}

/// Replaces the demo archive at `root`. A folder that holds something other than a demo
/// archive is refused and left alone.
pub fn write_demo_archive(root: &Path, now: UtcSeconds) -> Result<DemoReport> {
    let lock = ArchiveLock::acquire(root)?;
    clear(root)?;
    let marker = serde_json::json!({ "kind": "homedeck-demo-archive", "generated_at": now.0 });
    atomic_write(&root.join(MARKER_FILE), marker.to_string().as_bytes())?;
    let mut report = DemoReport {
        chats: 0,
        records: 0,
    };
    for script in scripts() {
        report.records += write_chat(root, script, now)?;
        report.chats += 1;
    }
    drop(lock);
    Ok(report)
}

fn clear(root: &Path) -> Result<()> {
    let failed = |error| ChatsError::io("list", root, error);
    let mut entries: Vec<PathBuf> = Vec::new();
    for entry in fs::read_dir(root).map_err(failed)? {
        let entry = entry.map_err(failed)?;
        if entry.file_name() != LOCK_FILE {
            entries.push(entry.path());
        }
    }
    if entries.is_empty() {
        return Ok(());
    }
    if !root.join(MARKER_FILE).is_file() {
        return Err(ChatsError::InvalidRoot(format!(
            "{} is not a demo archive",
            root.display()
        )));
    }
    // The marker goes last, so that a clearing cut short is still known for a demo archive.
    entries.sort_by_key(|path| path.ends_with(MARKER_FILE));
    for path in entries {
        let kind = fs::symlink_metadata(&path)
            .map_err(|error| ChatsError::io("inspect", &path, error))?
            .file_type();
        let removed = if kind.is_dir() {
            fs::remove_dir_all(&path)
        } else {
            fs::remove_file(&path)
        };
        removed.map_err(|error| ChatsError::io("remove", &path, error))?;
    }
    Ok(())
}

fn times(rng: &mut Rng, now: UtcSeconds) -> Vec<i64> {
    let mut moments = Vec::with_capacity(MESSAGES_PER_CHAT);
    for day in 0..EVERY_DAY_FOR {
        moments.push(offset(rng, now, day as u64));
    }
    while moments.len() < MESSAGES_PER_CHAT {
        let day = EVERY_DAY_FOR as u64 + rng.below(SPREAD_DAYS);
        moments.push(offset(rng, now, day));
    }
    moments.sort_unstable();
    moments.dedup();
    moments
}

fn offset(rng: &mut Rng, now: UtcSeconds, day: u64) -> i64 {
    let into_day = 600 + rng.below(DAY as u64 - 1200) as i64;
    now.0 - day as i64 * DAY - into_day
}

fn write_chat(root: &Path, script: &Script, now: UtcSeconds) -> Result<u64> {
    let mut rng = Rng::new(script.chat_id);
    let moments = times(&mut rng, now);
    let mut records = Vec::new();
    for (index, &date) in moments.iter().enumerate() {
        let msg_id = 100 + index as i64;
        let sender = rng.below(script.senders.len() as u64) as usize;
        let mut message = MessageRecord {
            chat_id: script.chat_id,
            msg_id,
            date: UtcSeconds(date),
            fetched_at: UtcSeconds(date + 5),
            text: String::new(),
            edit_date: None,
            sender_id: Some(FIRST_SENDER_ID + sender as i64 + script.chat_id.rem_euclid(1000) * 10),
            sender_name: Some(script.senders[sender].clone()),
            sender_username: None,
            reply_to_msg_id: None,
            topic_id: None,
            grouped_id: None,
            forwarded: false,
            service: None,
            link: None,
            media: None,
        };
        let pick =
            |list: &[String], rng: &mut Rng| list[rng.below(list.len() as u64) as usize].clone();
        if let Some((old, new)) = scheduled(&script.edits, index, 40, 30) {
            message.text = old.clone();
            records.push(Record::Message(message));
            records.push(Record::Edit(EditRecord {
                chat_id: script.chat_id,
                msg_id,
                edit_date: UtcSeconds(date + 600),
                fetched_at: UtcSeconds(date + 605),
                text: new.clone(),
                media: None,
                detected_by: "event".to_string(),
            }));
            continue;
        }
        if let Some(text) = scheduled(&script.deleted, index, 55, 35) {
            message.text = text.clone();
            records.push(Record::Message(message));
            records.push(Record::Delete(DeleteRecord {
                chat_id: script.chat_id,
                msg_ids: vec![msg_id],
                fetched_at: UtcSeconds(date + 3600),
                detected_by: "recheck".to_string(),
            }));
            continue;
        }
        match index % 17 {
            5 => message.text = pick(&script.links, &mut rng),
            11 => {
                let caption = rng.below(script.captions.len() as u64) as usize;
                message.text = script.captions[caption].clone();
                message.media = Some(media(caption));
            }
            3 | 9 | 14 if index > 3 => {
                message.text = pick(&script.replies, &mut rng);
                message.reply_to_msg_id = Some(msg_id - 1 - rng.below(3) as i64);
            }
            _ => {
                message.text = pick(&script.plain, &mut rng);
                if index % 3 == 0 {
                    let more = pick(&script.plain, &mut rng);
                    if more != message.text {
                        message.text = format!("{} {more}", message.text);
                    }
                }
            }
        }
        records.push(Record::Message(message));
    }
    let count = records.len() as u64;
    let folder = chat_folder_name(&slugify(&script.title), script.chat_id);
    let mut store = ChatStore::new(
        root,
        script.chat_id,
        folder,
        MAX_CHUNK_BYTES,
        FixedClock(now),
    );
    let mut state = store.open_or_create(&script.title, None)?;
    state = store.append(&state, &records)?;
    state.phase = Phase::Live.as_str().to_string();
    state.backfill.done = true;
    store.save(&state)?;
    Ok(count)
}

/// The item the schedule puts at `index`: the first at `start`, then one every `step`.
fn scheduled<T>(items: &[T], index: usize, start: usize, step: usize) -> Option<&T> {
    let since = index.checked_sub(start)?;
    if since % step != 0 {
        return None;
    }
    items.get(since / step)
}

fn media(caption: usize) -> MediaInfo {
    let (kind, mime, size) = match caption {
        0 | 1 => ("photo", "image/jpeg", 184_320),
        _ => ("voice", "audio/ogg", 42_000),
    };
    MediaInfo {
        kind: kind.to_string(),
        mime: Some(mime.to_string()),
        size: Some(size),
        duration: (kind == "voice").then_some(23),
        ..MediaInfo::default()
    }
}

#[cfg(test)]
mod tests;

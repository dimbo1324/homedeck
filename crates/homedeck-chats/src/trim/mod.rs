//! Trimming: whole oldest parts, one cut boundary part, the media of what was removed, and a
//! line in the trim log.
//!
//! Parts are deleted before `state.json` is saved. A crash in between is safe: recovery sees
//! the missing parts and raises the floor itself.

mod log;
mod plan;

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use crate::error::{ChatsError, Result};
use crate::fileio::{atomic_write, unlink_file};
use crate::layout::{iter_chat_folders, parse_part_key};
use crate::lock::ArchiveLock;
use crate::media_files::{delete_media, media_month_dir};
use crate::reader::{iter_part_records, read_part_lines, scan_part};
use crate::record::Record;
use crate::state::{ChatState, ChunkInfo, load_state, save_state};
use crate::time::UtcSeconds;
use crate::writer::Clock;

pub use log::TrimLogEntry;
pub use plan::{TrimPlan, plan_trim};

pub const ALLOWED_PERCENTS: [u8; 3] = [25, 50, 75];
pub const FLOOR_REASON_DISK: &str = "disk";
const SECONDS_PER_DAY: i64 = 86_400;

type Chunks = BTreeMap<String, ChunkInfo>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrimmedPart {
    pub chat_id: i64,
    pub part: String,
    pub records: u64,
    pub first_id: i64,
    pub last_id: i64,
    pub bytes: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TrimReport {
    pub deleted_parts: Vec<TrimmedPart>,
    pub trimmed_records: u64,
    pub freed_bytes: u64,
    pub per_chat: BTreeMap<i64, u64>,
    /// Media files that could not be deleted; their messages are gone.
    pub media_left: Vec<PathBuf>,
}

/// What a trim would do to one chat; `bytes_freed` is approximate for the cut part.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatTrimPreview {
    pub chat_id: i64,
    pub title: String,
    pub records_total: u64,
    pub records_deleted: u64,
    pub parts_deleted: usize,
    pub bytes_freed: u64,
    pub oldest_after: Option<UtcSeconds>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrimPreview {
    pub pct: u8,
    pub chats: Vec<ChatTrimPreview>,
}

impl TrimPreview {
    pub fn records_deleted(&self) -> u64 {
        self.chats.iter().map(|chat| chat.records_deleted).sum()
    }

    pub fn parts_deleted(&self) -> usize {
        self.chats.iter().map(|chat| chat.parts_deleted).sum()
    }

    pub fn bytes_freed(&self) -> u64 {
        self.chats.iter().map(|chat| chat.bytes_freed).sum()
    }
}

fn check_percent(pct: u8) -> Result<()> {
    if ALLOWED_PERCENTS.contains(&pct) {
        Ok(())
    } else {
        Err(ChatsError::InvalidPercent { pct })
    }
}

fn month_of(key: &str) -> &str {
    key.split_once('_').map_or(key, |(month, _)| month)
}

fn part_path(folder: &Path, key: &str) -> PathBuf {
    folder.join(format!("{key}.jsonl"))
}

/// Every chat of the archive, disabled ones included. A chat whose state cannot be read now is
/// left out.
fn chats(root: &Path) -> Result<Vec<(PathBuf, ChatState)>> {
    let mut found = Vec::new();
    let mut known = BTreeSet::new();
    for folder in iter_chat_folders(root)? {
        match load_state(&folder) {
            Ok(Some(state)) if known.insert(state.chat_id) => found.push((folder, state)),
            Ok(_) | Err(ChatsError::StateUnreadable { .. }) => {}
            Err(error) => return Err(error),
        }
    }
    Ok(found)
}

/// The listed parts that are real part files of this folder, oldest first.
fn existing_chunks(folder: &Path, state: &ChatState) -> Chunks {
    state
        .chunks
        .iter()
        .filter(|(key, _)| parse_part_key(key).is_some() && part_path(folder, key).is_file())
        .map(|(key, info)| (key.clone(), *info))
        .collect()
}

fn message_ids(path: &Path) -> Result<BTreeSet<i64>> {
    let mut ids = BTreeSet::new();
    for record in iter_part_records(path)? {
        if let Record::Message(message) = record? {
            ids.insert(message.msg_id);
        }
    }
    Ok(ids)
}

fn first_remaining_id(folder: &Path, chunks: &Chunks) -> Result<Option<i64>> {
    for key in chunks.keys() {
        for record in iter_part_records(&part_path(folder, key))? {
            if let Record::Message(message) = record? {
                return Ok(Some(message.msg_id));
            }
        }
    }
    Ok(None)
}

/// What one trim of one chat has done so far; saved even when it fails half-way.
#[derive(Default)]
struct Done {
    deleted: Vec<TrimmedPart>,
    removed: u64,
    freed: u64,
    cut_part: Option<String>,
    media_left: Vec<PathBuf>,
}

/// Trims a locked archive.
pub struct Trimmer<'a, C> {
    lock: &'a ArchiveLock,
    clock: C,
}

impl<'a, C: Clock> Trimmer<'a, C> {
    pub fn new(lock: &'a ArchiveLock, clock: C) -> Self {
        Self { lock, clock }
    }

    /// Removes the oldest `pct` percent of the records of every chat, or of one.
    pub fn trim_percent(&self, pct: u8, chat_id: Option<i64>) -> Result<TrimReport> {
        check_percent(pct)?;
        let mut selected = chats(self.lock.root())?;
        if let Some(wanted) = chat_id {
            selected.retain(|(_, state)| state.chat_id == wanted);
            if selected.is_empty() {
                return Err(ChatsError::UnknownChat { chat_id: wanted });
            }
        }
        let mut report = TrimReport::default();
        for (folder, state) in selected {
            self.trim_chat(&folder, &state, pct, &mut report)?;
        }
        Ok(report)
    }

    fn trim_chat(
        &self,
        folder: &Path,
        state: &ChatState,
        pct: u8,
        report: &mut TrimReport,
    ) -> Result<()> {
        let chunks = existing_chunks(folder, state);
        let Some(plan) = plan_trim(&chunks, pct) else {
            return Ok(());
        };
        let mut done = Done::default();
        let outcome = remove_planned(folder, state.chat_id, &chunks, &plan, &mut done);
        if outcome.is_ok() || !done.deleted.is_empty() || done.cut_part.is_some() {
            self.save_manual(folder, state, chunks, pct, done, report)?;
        }
        outcome
    }

    fn save_manual(
        &self,
        folder: &Path,
        state: &ChatState,
        mut remaining: Chunks,
        pct: u8,
        done: Done,
        report: &mut TrimReport,
    ) -> Result<()> {
        for part in &done.deleted {
            remaining.remove(&part.part);
        }
        if let Some(key) = &done.cut_part {
            remaining.insert(key.clone(), scan_part(&part_path(folder, key))?);
        }
        let reason = format!("manual_trim_{pct}");
        let floor = first_remaining_id(folder, &remaining)?.unwrap_or(state.last_id);
        self.save_state(folder, state, remaining, floor, &reason)?;
        self.log(&TrimLogEntry {
            when: self.clock.now(),
            kind: "manual",
            chat_id: state.chat_id,
            pct: Some(pct),
            parts: done.deleted.iter().map(|part| part.part.clone()).collect(),
            records: done.removed,
            bytes: done.freed,
            reason: &reason,
        })?;
        report.trimmed_records += done.removed;
        report.freed_bytes += done.freed;
        report.per_chat.insert(state.chat_id, done.removed);
        report.deleted_parts.extend(done.deleted);
        report.media_left.extend(done.media_left);
        Ok(())
    }

    fn save_state(
        &self,
        folder: &Path,
        state: &ChatState,
        chunks: Chunks,
        floor: i64,
        reason: &str,
    ) -> Result<()> {
        save_state(
            folder,
            &ChatState {
                chunks,
                floor_id: state.floor_id.max(floor),
                floor_reason: Some(reason.to_string()),
                updated_at: self.clock.now(),
                ..state.clone()
            },
        )
    }

    fn log(&self, entry: &TrimLogEntry<'_>) -> Result<()> {
        log::append(self.lock.root(), entry)
    }

    /// For a full disk: deletes the oldest part among all chats that ended more than
    /// `protect_recent_days` ago. Deleted for good, since the recycle bin would free nothing.
    pub fn delete_oldest_part(&self, protect_recent_days: u32) -> Result<Option<TrimmedPart>> {
        let cutoff = self.clock.now().0 - i64::from(protect_recent_days) * SECONDS_PER_DAY;
        let mut oldest: Option<(UtcSeconds, PathBuf, ChatState, String)> = None;
        for (folder, state) in chats(self.lock.root())? {
            let Some(key) = existing_chunks(&folder, &state).into_keys().next() else {
                continue;
            };
            if let Some(date) = old_enough(&part_path(&folder, &key), &key, cutoff)?
                && oldest.as_ref().is_none_or(|(found, ..)| date < *found)
            {
                oldest = Some((date, folder, state, key));
            }
        }
        let Some((_, folder, state, key)) = oldest else {
            return Ok(None);
        };
        let mut chunks = existing_chunks(&folder, &state);
        let Some(info) = chunks.remove(&key) else {
            return Ok(None);
        };
        let (part, _) = drop_part(&folder, state.chat_id, &key, &info)?;
        let floor = chunks
            .values()
            .map(|chunk| chunk.first_id)
            .find(|id| *id != 0)
            .unwrap_or(info.last_id);
        self.save_state(&folder, &state, chunks, floor, FLOOR_REASON_DISK)?;
        self.log(&TrimLogEntry {
            when: self.clock.now(),
            kind: "disk",
            chat_id: state.chat_id,
            pct: None,
            parts: vec![key],
            records: info.records,
            bytes: part.bytes,
            reason: FLOOR_REASON_DISK,
        })?;
        Ok(Some(part))
    }
}

fn remove_planned(
    folder: &Path,
    chat_id: i64,
    chunks: &Chunks,
    plan: &TrimPlan,
    done: &mut Done,
) -> Result<()> {
    for key in &plan.whole {
        let (part, media_left) = drop_part(folder, chat_id, key, &chunks[key])?;
        done.removed += part.records;
        done.freed += part.bytes;
        done.deleted.push(part);
        done.media_left.extend(media_left);
    }
    if let Some(key) = &plan.boundary {
        let (freed, ids) = cut_boundary(&part_path(folder, key), plan.skip)?;
        done.cut_part = Some(key.clone());
        done.removed += plan.skip;
        done.freed += freed;
        done.media_left
            .extend(delete_media(folder, month_of(key), &ids)?);
    }
    Ok(())
}

/// Deletes one whole part and the media of its messages. The part is decoded only when its
/// month has a media folder.
fn drop_part(
    folder: &Path,
    chat_id: i64,
    key: &str,
    info: &ChunkInfo,
) -> Result<(TrimmedPart, Vec<PathBuf>)> {
    let path = part_path(folder, key);
    let bytes = fs::metadata(&path)
        .map_err(|error| ChatsError::io("inspect", &path, error))?
        .len();
    let month = month_of(key);
    let ids = if media_month_dir(folder, month).is_dir() {
        message_ids(&path)?
    } else {
        BTreeSet::new()
    };
    unlink_file(&path, false)?;
    let part = TrimmedPart {
        chat_id,
        part: key.to_string(),
        records: info.records,
        first_id: info.first_id,
        last_id: info.last_id,
        bytes,
    };
    // The part is gone already, so a media folder that cannot be listed must not hide that.
    let media_left =
        delete_media(folder, month, &ids).unwrap_or_else(|_| vec![media_month_dir(folder, month)]);
    Ok((part, media_left))
}

/// Drops the first `skip` records; the kept lines are copied byte for byte.
fn cut_boundary(path: &Path, skip: u64) -> Result<(u64, BTreeSet<i64>)> {
    let lines = read_part_lines(path)?;
    let old_size = fs::metadata(path)
        .map_err(|error| ChatsError::io("inspect", path, error))?
        .len();
    let mut seen = 0;
    let mut ids = BTreeSet::new();
    let mut kept = lines.iter();
    while seen < skip {
        let Some(line) = kept.next() else { break };
        if let Some(record) = &line.record {
            seen += 1;
            if let Record::Message(message) = record {
                ids.insert(message.msg_id);
            }
        }
    }
    let payload: Vec<u8> = kept.flat_map(|line| line.data.iter().copied()).collect();
    atomic_write(path, &payload)?;
    Ok((old_size.saturating_sub(payload.len() as u64), ids))
}

fn month_start(month: &str) -> Option<i64> {
    UtcSeconds::parse(&format!("{month}-01T00:00:00Z")).map(|moment| moment.0)
}

fn next_month_start(month: &str) -> Option<i64> {
    let (year, number) = month.split_once('-')?;
    let (year, number): (u16, u8) = (year.parse().ok()?, number.parse().ok()?);
    if number == 12 {
        month_start(&format!("{:04}-01", year + 1))
    } else {
        month_start(&format!("{year:04}-{:02}", number + 1))
    }
}

/// The date of the part's first message when all of the part is older than `cutoff`. A month
/// that ended before the cutoff is read only up to its first message.
fn old_enough(path: &Path, key: &str, cutoff: i64) -> Result<Option<UtcSeconds>> {
    let month = month_of(key);
    let Some(start) = month_start(month) else {
        return Ok(None);
    };
    let month_is_old = next_month_start(month).is_some_and(|end| end <= cutoff);
    let mut first = None;
    let mut last = start;
    for record in iter_part_records(path)? {
        let record = record?;
        last = last.max(record.event_date().0);
        if first.is_none()
            && let Record::Message(message) = &record
        {
            first = Some(message.date);
            if month_is_old {
                break;
            }
        }
    }
    Ok((last < cutoff).then(|| first.unwrap_or(UtcSeconds(start))))
}

/// What [`Trimmer::trim_percent`] would remove. Reads without the lock, so it is an estimate
/// while a collector writes.
pub fn preview_percent(root: &Path, pct: u8, chat_id: Option<i64>) -> Result<TrimPreview> {
    check_percent(pct)?;
    let previews = chats(root)?
        .into_iter()
        .filter(|(_, state)| chat_id.is_none_or(|wanted| wanted == state.chat_id))
        .map(|(folder, state)| preview_chat(&folder, &state, pct))
        .collect::<Result<_>>()?;
    Ok(TrimPreview {
        pct,
        chats: previews,
    })
}

fn preview_chat(folder: &Path, state: &ChatState, pct: u8) -> Result<ChatTrimPreview> {
    let chunks = existing_chunks(folder, state);
    let mut preview = ChatTrimPreview {
        chat_id: state.chat_id,
        title: state.title.clone(),
        records_total: chunks.values().map(|chunk| chunk.records).sum(),
        records_deleted: 0,
        parts_deleted: 0,
        bytes_freed: 0,
        oldest_after: None,
    };
    let Some(plan) = plan_trim(&chunks, pct) else {
        return Ok(preview);
    };
    let size = |key: &String| {
        fs::metadata(part_path(folder, key)).map_or(chunks[key].bytes, |meta| meta.len())
    };
    preview.records_deleted = plan.target;
    preview.parts_deleted = plan.whole.len();
    preview.bytes_freed = plan.whole.iter().map(size).sum();
    if let Some(key) = &plan.boundary {
        preview.bytes_freed += size(key) * plan.skip / chunks[key].records.max(1);
    }
    let rest: Vec<&String> = chunks.keys().skip(plan.whole.len()).collect();
    preview.oldest_after = first_message_date(folder, &rest, plan.skip)?;
    Ok(preview)
}

fn first_message_date(
    folder: &Path,
    keys: &[&String],
    mut skip: u64,
) -> Result<Option<UtcSeconds>> {
    for key in keys {
        for record in iter_part_records(&part_path(folder, key))? {
            let record = record?;
            if skip > 0 {
                skip -= 1;
            } else if let Record::Message(message) = record {
                return Ok(Some(message.date));
            }
        }
    }
    Ok(None)
}

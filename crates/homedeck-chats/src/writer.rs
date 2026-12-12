//! Writing month parts. No file stays open between calls (Windows would refuse to delete
//! them), and `state.json` is saved only after the data it describes is written and synced.

use std::fs;
use std::ops::Range;
use std::path::{Path, PathBuf};

use crate::error::{ChatsError, Result};
use crate::fileio::{Fs, RealFs, append_line_with, atomic_write_with};
use crate::layout::{MAX_PART_NUMBER, STATE_FILE, parse_part_name, part_file_name, part_key};
use crate::month_commit::{commit_month, month_parts, replay_month};
use crate::reader::{EMPTY_CHUNK, PartLine, chunk_info, read_part_lines, scan_part};
use crate::record::write::json_line_bytes;
use crate::record::{MessageRecord, Record};
use crate::state::{ChatState, ChunkInfo, later, state_bytes};
use crate::time::UtcSeconds;

/// Where a time stamp comes from. Nothing in this crate reads the system clock; the caller
/// hands one in.
pub trait Clock {
    fn now(&self) -> UtcSeconds;
}

impl<T: Clock + ?Sized> Clock for &T {
    fn now(&self) -> UtcSeconds {
        (**self).now()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FixedClock(pub UtcSeconds);

impl Clock for FixedClock {
    fn now(&self) -> UtcSeconds {
        self.0
    }
}

#[derive(Debug, Clone, Copy)]
pub struct FnClock<F>(pub F);

impl<F: Fn() -> UtcSeconds> Clock for FnClock<F> {
    fn now(&self) -> UtcSeconds {
        (self.0)()
    }
}

pub fn save_state_with(fs: &impl Fs, folder: &Path, state: &ChatState) -> Result<()> {
    fs::create_dir_all(folder).map_err(|error| ChatsError::io("create", folder, error))?;
    atomic_write_with(fs, &folder.join(STATE_FILE), &state_bytes(state))
}

/// Sort key inside a part: the id, and on an equal id a message before other kinds.
fn message_order(record: &Record) -> (i64, u8) {
    (
        record.sort_id(),
        u8::from(!matches!(record, Record::Message(_))),
    )
}

/// Sorts by message order; a line that does not parse keeps its place after the line that
/// preceded it.
fn sorted_lines(lines: Vec<PartLine>) -> Vec<PartLine> {
    let mut key = (0, 0);
    let mut keyed: Vec<((i64, u8), usize, PartLine)> = Vec::with_capacity(lines.len());
    for (position, line) in lines.into_iter().enumerate() {
        if let Some(record) = &line.record {
            key = message_order(record);
        }
        keyed.push((key, position, line));
    }
    keyed.sort_by_key(|(key, position, _)| (*key, *position));
    keyed.into_iter().map(|(_, _, line)| line).collect()
}

fn newest_message_date<'a>(records: impl IntoIterator<Item = &'a Record>) -> Option<UtcSeconds> {
    records
        .into_iter()
        .filter_map(|record| match record {
            Record::Message(message) => Some(message.date),
            _ => None,
        })
        .max()
}

struct AppendTarget {
    path: PathBuf,
    key: String,
    base: ChunkInfo,
}

pub struct ChunkWriter<C, F = RealFs> {
    folder: PathBuf,
    max_chunk_bytes: u64,
    clock: C,
    fs: F,
}

impl<C: Clock> ChunkWriter<C, RealFs> {
    pub fn new(folder: impl Into<PathBuf>, max_chunk_bytes: u64, clock: C) -> Self {
        Self::with_fs(folder, max_chunk_bytes, clock, RealFs)
    }
}

impl<C: Clock, F: Fs> ChunkWriter<C, F> {
    pub fn with_fs(folder: impl Into<PathBuf>, max_chunk_bytes: u64, clock: C, fs: F) -> Self {
        Self {
            folder: folder.into(),
            max_chunk_bytes,
            clock,
            fs,
        }
    }

    pub fn folder(&self) -> &Path {
        &self.folder
    }

    /// Stamps `updated_at` with the clock and saves.
    pub fn update_state(&self, state: &ChatState) -> Result<ChatState> {
        let state = ChatState {
            updated_at: self.clock.now(),
            ..state.clone()
        };
        save_state_with(&self.fs, &self.folder, &state)?;
        Ok(state)
    }

    /// Live append. Every target part is checked before the first byte is written, so a
    /// refusal changes nothing; `state.json` is saved after the data is synced and closed.
    pub fn append(&self, state: &ChatState, records: &[Record]) -> Result<ChatState> {
        if records.is_empty() {
            return Ok(state.clone());
        }
        let mut ordered: Vec<(String, &Record)> = records
            .iter()
            .map(|record| (record.event_date().month_key(), record))
            .collect();
        ordered.sort_by_key(|(month, record)| (month.clone(), record.sort_id()));

        let mut batches: Vec<(AppendTarget, Range<usize>)> = Vec::new();
        let mut start = 0;
        while start < ordered.len() {
            let month = &ordered[start].0;
            let end = ordered[start..]
                .iter()
                .position(|(other, _)| other != month)
                .map_or(ordered.len(), |offset| start + offset);
            batches.push((self.append_target(month, state)?, start..end));
            start = end;
        }

        fs::create_dir_all(&self.folder)
            .map_err(|error| ChatsError::io("create", &self.folder, error))?;
        let mut chunks = state.chunks.clone();
        let mut last_id = state.last_id;
        for (target, range) in batches {
            let batch: Vec<&Record> = ordered[range].iter().map(|(_, record)| *record).collect();
            let bytes: Vec<u8> = batch
                .iter()
                .flat_map(|record| json_line_bytes(record))
                .collect();
            append_line_with(&self.fs, &target.path, &bytes)?;
            let size = fs::metadata(&target.path)
                .map_err(|error| ChatsError::io("inspect", &target.path, error))?
                .len();
            chunks.insert(
                target.key,
                chunk_info(batch.iter().copied(), size, target.base),
            );
            for record in &batch {
                if let Record::Message(message) = record {
                    last_id = last_id.max(message.msg_id);
                }
            }
        }
        let newest = later(
            state.newest_date,
            newest_message_date(ordered.iter().map(|(_, record)| *record)),
        );
        self.update_state(&ChatState {
            chunks,
            last_id,
            newest_date: newest,
            ..state.clone()
        })
    }

    fn append_target(&self, month: &str, state: &ChatState) -> Result<AppendTarget> {
        let path = self.next_append_path(month)?;
        let key = path
            .file_stem()
            .map(|stem| stem.to_string_lossy().into_owned())
            .unwrap_or_default();
        let exists = path.exists();
        if state.chunks.contains_key(&key) && !exists {
            return Err(ChatsError::PartMissing {
                folder: self.folder.clone(),
                part: key,
            });
        }
        let base = match state.chunks.get(&key) {
            Some(info) => *info,
            None if exists => scan_part(&path)?,
            None => EMPTY_CHUNK,
        };
        Ok(AppendTarget { path, key, base })
    }

    fn next_append_path(&self, month: &str) -> Result<PathBuf> {
        let parts = month_parts(&self.folder, month)?;
        let Some(last) = parts.last() else {
            return Ok(self.folder.join(part_file_name(month, 1)));
        };
        let size = fs::metadata(last)
            .map_err(|error| ChatsError::io("inspect", last, error))?
            .len();
        if size < self.max_chunk_bytes {
            return Ok(last.clone());
        }
        let number = last
            .file_name()
            .and_then(|name| name.to_str())
            .and_then(parse_part_name)
            .map_or(parts.len(), |(_, number)| usize::from(number));
        if number >= usize::from(MAX_PART_NUMBER) {
            return Err(ChatsError::TooManyParts {
                month: month.to_string(),
            });
        }
        let next = u16::try_from(number + 1).unwrap_or(MAX_PART_NUMBER);
        Ok(self.folder.join(part_file_name(month, next)))
    }

    /// Backfill: replaces all parts of `month` in one crash-safe step. The first occurrence of
    /// a duplicate id wins.
    pub fn write_month(
        &self,
        state: &ChatState,
        month: &str,
        messages: &[MessageRecord],
    ) -> Result<ChatState> {
        let mut by_id: std::collections::BTreeMap<i64, &MessageRecord> = Default::default();
        for message in messages.iter().rev() {
            by_id.insert(message.msg_id, message);
        }
        if by_id.is_empty() {
            return Ok(state.clone());
        }
        let lines: Vec<PartLine> = by_id
            .values()
            .map(|message| {
                let record = Record::Message((*message).clone());
                PartLine {
                    data: json_line_bytes(&record),
                    record: Some(record),
                }
            })
            .collect();
        let groups = self.group_lines(month, &lines)?;
        replay_month(&self.fs, &self.folder, month)?;
        self.write_groups(state, month, &lines, &groups)
    }

    /// Adds messages to a month that may already hold parts, keeping every existing line byte
    /// for byte (messages, edits, deletes, media marks, lines this version cannot read);
    /// known ids are not replaced. Holds one month in memory, which is the format's own limit.
    pub fn merge_month(
        &self,
        state: &ChatState,
        month: &str,
        messages: &[MessageRecord],
    ) -> Result<ChatState> {
        replay_month(&self.fs, &self.folder, month)?;
        let mut existing = Vec::new();
        for path in month_parts(&self.folder, month)? {
            existing.extend(read_part_lines(&path)?);
        }
        if existing.is_empty() {
            return self.write_month(state, month, messages);
        }
        let known: std::collections::BTreeSet<i64> = existing
            .iter()
            .filter_map(|line| match &line.record {
                Some(Record::Message(message)) => Some(message.msg_id),
                _ => None,
            })
            .collect();
        let mut fresh: std::collections::BTreeMap<i64, &MessageRecord> = Default::default();
        for message in messages.iter().rev() {
            if !known.contains(&message.msg_id) {
                fresh.insert(message.msg_id, message);
            }
        }
        if fresh.is_empty() {
            return Ok(state.clone());
        }
        existing.extend(fresh.values().map(|message| {
            let record = Record::Message((*message).clone());
            PartLine {
                data: json_line_bytes(&record),
                record: Some(record),
            }
        }));
        let lines = sorted_lines(existing);
        let groups = self.group_lines(month, &lines)?;
        self.write_groups(state, month, &lines, &groups)
    }

    /// A part closes when its size reached the limit or passed it, so the line that
    /// overflowed stays in it. Refuses a month that would need more than 999 parts.
    fn group_lines(&self, month: &str, lines: &[PartLine]) -> Result<Vec<Range<usize>>> {
        let mut groups = Vec::new();
        let (mut begin, mut size) = (0, 0u64);
        for (index, line) in lines.iter().enumerate() {
            size += line.data.len() as u64;
            if size >= self.max_chunk_bytes {
                groups.push(begin..index + 1);
                begin = index + 1;
                size = 0;
            }
        }
        if begin < lines.len() {
            groups.push(begin..lines.len());
        }
        if groups.len() > usize::from(MAX_PART_NUMBER) {
            return Err(ChatsError::TooManyParts {
                month: month.to_string(),
            });
        }
        Ok(groups)
    }

    fn write_groups(
        &self,
        state: &ChatState,
        month: &str,
        lines: &[PartLine],
        groups: &[Range<usize>],
    ) -> Result<ChatState> {
        fs::create_dir_all(&self.folder)
            .map_err(|error| ChatsError::io("create", &self.folder, error))?;
        let payloads: Vec<Vec<u8>> = groups
            .iter()
            .map(|range| {
                lines[range.clone()]
                    .iter()
                    .flat_map(|line| line.data.iter().copied())
                    .collect()
            })
            .collect();
        commit_month(&self.fs, &self.folder, month, &payloads)?;

        let prefix = format!("{month}_");
        let mut chunks = state.chunks.clone();
        chunks.retain(|key, _| !key.starts_with(&prefix));
        for (number, (range, payload)) in (1u16..).zip(groups.iter().zip(&payloads)) {
            let records = lines[range.clone()]
                .iter()
                .filter_map(|line| line.record.as_ref());
            chunks.insert(
                part_key(month, number),
                chunk_info(records, payload.len() as u64, EMPTY_CHUNK),
            );
        }
        let newest = later(
            state.newest_date,
            newest_message_date(lines.iter().filter_map(|line| line.record.as_ref())),
        );
        self.update_state(&ChatState {
            chunks,
            newest_date: newest,
            ..state.clone()
        })
    }
}

//! The incremental pass over the archive.
//!
//! | What a part looks like | What happens |
//! |---|---|
//! | no mark | read from the start |
//! | grew, and what was read is unchanged | read from the mark |
//! | gone | messages below the oldest one left are dropped |
//! | what was read has changed | the whole chat is re-read (reconcile) |
//! | the chat has a commit journal | left for the next pass |
//!
//! Work is done in steps of at most [`BATCH_RECORDS`] lines, one transaction each, so the
//! finished part of a long first build can already be searched, and a cancel takes effect
//! between two steps.

use std::collections::{BTreeMap, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use homedeck_chats::layout::{JOURNAL_SUFFIX, iter_chat_folders, parse_part_name};
use homedeck_chats::reader::first_message;
use homedeck_chats::record::read::decode_line;
use homedeck_chats::state::load_state;
use homedeck_chats::{ChatState, ChatsError, UtcSeconds};
use homedeck_core::CancellationToken;

use super::BATCH_RECORDS;
use super::cursor::{PartCursor, PartInfo, PartMark};
use super::writer::{ChatRow, IndexWriter};
use crate::error::Result;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Progress {
    /// Whether another step has work to do.
    pub more: bool,
    /// Whether every chat was indexed to its end at least once.
    pub ready: bool,
    pub indexed: u64,
    /// Records in the archive, which is somewhat more than its messages.
    pub total: u64,
    /// Chats left for the next pass: being rewritten, or not readable right now.
    pub postponed: usize,
}

struct Item {
    chat_id: i64,
    todo: VecDeque<PartInfo>,
    all: Vec<PartInfo>,
    marks: BTreeMap<String, PartMark>,
    reconcile: bool,
    cursor: Option<PartCursor>,
}

pub struct IndexBuilder<'a> {
    writer: &'a mut IndexWriter,
    root: PathBuf,
    queue: Option<VecDeque<Item>>,
    ready: bool,
    postponed: usize,
    total: u64,
}

impl<'a> IndexBuilder<'a> {
    pub fn new(writer: &'a mut IndexWriter, root: &Path) -> Self {
        Self {
            writer,
            root: root.to_path_buf(),
            queue: None,
            ready: false,
            postponed: 0,
            total: 0,
        }
    }

    /// One whole pass. `true` when it ran to its end, `false` when it was cancelled.
    pub fn run_pass(
        &mut self,
        now: UtcSeconds,
        cancel: &CancellationToken,
        mut progress: impl FnMut(Progress),
    ) -> Result<bool> {
        loop {
            if cancel.is_cancelled() {
                self.queue = None;
                return Ok(false);
            }
            let step = self.step(now)?;
            progress(step);
            if !step.more {
                return Ok(true);
            }
        }
    }

    /// One bounded piece of work, in one transaction.
    pub fn step(&mut self, now: UtcSeconds) -> Result<Progress> {
        let outcome = self.advance(now);
        if outcome.is_err() {
            self.queue = None;
        }
        outcome
    }

    fn advance(&mut self, now: UtcSeconds) -> Result<Progress> {
        let mut queue = match self.queue.take() {
            Some(queue) => queue,
            None => {
                self.postponed = 0;
                self.plan_pass()?
            }
        };
        if let Some(mut item) = queue.pop_front() {
            if !self.index_batch(&mut item)? {
                queue.push_front(item);
            }
            self.queue = Some(queue);
            let progress = self.progress(true)?;
            if !self.ready {
                self.writer
                    .set_status(false, progress.total, &now.format_z())?;
            }
            return Ok(progress);
        }
        self.ready = self.ready || self.postponed == 0;
        let progress = self.progress(false)?;
        self.writer
            .set_status(self.ready, progress.total, &now.format_z())?;
        Ok(progress)
    }

    fn progress(&self, more: bool) -> Result<Progress> {
        let indexed = self.writer.indexed_count()?;
        Ok(Progress {
            more,
            ready: self.ready,
            indexed,
            total: if self.ready {
                indexed
            } else {
                self.total.max(indexed)
            },
            postponed: self.postponed,
        })
    }

    fn plan_pass(&mut self) -> Result<VecDeque<Item>> {
        let mut queue = VecDeque::new();
        // An archive on a drive that is not plugged in now is not an empty archive.
        if !self.root.is_dir() {
            self.postponed += 1;
            return Ok(queue);
        }
        let mut rows = self.writer.chat_rows()?;
        let mut seen = std::collections::BTreeSet::new();
        self.total = 0;
        for folder in iter_chat_folders(&self.root)? {
            let state = match load_state(&folder) {
                Ok(Some(state)) => state,
                Ok(None) => continue,
                Err(ChatsError::StateUnreadable { .. }) => {
                    self.postponed += 1;
                    continue;
                }
                Err(error) => return Err(error.into()),
            };
            if !seen.insert(state.chat_id) {
                continue;
            }
            self.total += state.total_records();
            let row = rows.remove(&state.chat_id);
            if let Some(item) = self.plan_chat(&folder, &state, row)? {
                queue.push_back(item);
            }
        }
        for (chat_id, row) in rows {
            if !self.root.join(&row.folder).is_dir() {
                self.writer.drop_chat(chat_id)?;
            }
        }
        Ok(queue)
    }

    fn plan_chat(
        &mut self,
        folder: &Path,
        state: &ChatState,
        row: Option<ChatRow>,
    ) -> Result<Option<Item>> {
        let Some(parts) = list_parts(folder) else {
            self.postponed += 1;
            return Ok(None);
        };
        let reconcile = row.as_ref().is_some_and(|row| row.reconciling);
        let current = ChatRow {
            title: state.title.replace('\0', ""),
            username: state.username.clone(),
            folder: folder
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default(),
            reconciling: reconcile,
        };
        if row.as_ref() != Some(&current) {
            self.writer.upsert_chat(state.chat_id, &current)?;
        }
        let marks = self.writer.marks(state.chat_id)?;
        let gone: Vec<String> = marks
            .keys()
            .filter(|name| parts.iter().all(|part| part.name != **name))
            .cloned()
            .collect();
        if !gone.is_empty() {
            let paths: Vec<PathBuf> = parts.iter().map(|part| part.path.clone()).collect();
            let Ok(first) = first_message(&paths, false) else {
                self.postponed += 1;
                return Ok(None);
            };
            let floor = first.map_or(i64::MAX, |message| message.msg_id.max(state.floor_id));
            self.writer.forget_trimmed(state.chat_id, floor, &gone)?;
        }
        let todo: VecDeque<PartInfo> = parts
            .iter()
            .filter(|part| !marks.get(&part.name).is_some_and(|mark| part.matches(mark)))
            .cloned()
            .collect();
        if todo.is_empty() && !reconcile {
            return Ok(None);
        }
        Ok(Some(Item {
            chat_id: state.chat_id,
            todo,
            all: parts,
            marks,
            reconcile,
            cursor: None,
        }))
    }

    /// Indexes up to one batch; `true` when the chat is finished for this pass.
    fn index_batch(&mut self, item: &mut Item) -> Result<bool> {
        let mut records = Vec::new();
        let mut marks = Vec::new();
        let mut budget = BATCH_RECORDS;
        while budget > 0 {
            let Some(info) = item.todo.front() else { break };
            let cursor = match item.cursor.take() {
                Some(cursor) => Ok(Some(cursor)),
                None => match item.marks.get(&info.name) {
                    Some(mark) => PartCursor::resume(info.clone(), mark),
                    None => Ok(Some(PartCursor::start(info.clone()))),
                },
            };
            let lines = match cursor {
                Ok(Some(mut cursor)) => cursor.read_lines(budget).inspect(|_| {
                    item.cursor = Some(cursor);
                }),
                Ok(None) => {
                    self.writer.begin_reconcile(item.chat_id)?;
                    item.todo = item.all.iter().cloned().collect();
                    item.marks.clear();
                    item.reconcile = true;
                    return Ok(false);
                }
                Err(error) => Err(error),
            };
            match lines {
                Ok(Some(lines)) => {
                    budget -= lines.len();
                    records.extend(lines.iter().filter_map(|line| decode_line(line)));
                }
                Ok(None) => {
                    marks.extend(item.cursor.take().map(|cursor| cursor.mark(true)));
                    item.todo.pop_front();
                }
                // Busy or gone since it was listed: what was read before it is kept back too,
                // because its mark was not saved. The next pass reads it again.
                Err(_) => {
                    self.postponed += 1;
                    return Ok(true);
                }
            }
        }
        marks.extend(item.cursor.as_ref().map(|cursor| cursor.mark(false)));
        if !records.is_empty() || !marks.is_empty() {
            self.writer.apply(item.chat_id, &records, &marks)?;
        }
        let done = item.todo.is_empty();
        if done && item.reconcile {
            self.writer.finish_reconcile(item.chat_id)?;
        }
        Ok(done)
    }
}

/// The parts with their size and time; `None` while a month is being rewritten, or when the
/// folder cannot be listed now.
fn list_parts(folder: &Path) -> Option<Vec<PartInfo>> {
    let mut parts = Vec::new();
    for entry in fs::read_dir(folder).ok()? {
        let entry = entry.ok()?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.ends_with(JOURNAL_SUFFIX) {
            return None;
        }
        if parse_part_name(&name).is_none() || !entry.file_type().ok()?.is_file() {
            continue;
        }
        // Not `entry.metadata()`: on Windows that is the directory's copy, which lags behind.
        let meta = fs::metadata(entry.path()).ok()?;
        let modified = meta.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
        parts.push(PartInfo {
            path: entry.path(),
            name,
            size: meta.len(),
            mtime_ns: i64::try_from(modified.as_nanos()).unwrap_or(i64::MAX),
        });
    }
    parts.sort_by(|a, b| a.name.cmp(&b.name));
    Some(parts)
}

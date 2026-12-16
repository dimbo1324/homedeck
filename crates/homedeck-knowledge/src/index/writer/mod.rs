//! The writing side of the index.
//!
//! A batch goes in as one transaction with the watermarks of the parts it came from, so a
//! crash leaves both or neither, and every operation may be repeated. An edit or a deletion
//! may be read before its message; it waits in `pending`.
//!
//! A **reconcile** re-reads a whole chat without a gap in the results: the chat's generation
//! goes up, rows are stamped with it as they are met again, and rows of the older generation
//! are swept at the end.

use std::collections::BTreeMap;
use std::fs::{self, File, OpenOptions, TryLockError};
use std::path::{Path, PathBuf};

use homedeck_chats::record::Record;
use rusqlite::{Connection, Transaction, TransactionBehavior, params};

use super::cursor::PartMark;
use super::schema::{check_trigram, delete_index, open_for_writing};
use crate::error::{KnowledgeError, Result};
use crate::threads;
use crate::topics::TopicSet;

mod batch;

use batch::{Batch, chat_choice};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ChatRow {
    pub title: String,
    pub username: Option<String>,
    pub folder: String,
    pub reconciling: bool,
}

/// The one writer of an index file. A lock beside the file keeps a second process out.
#[derive(Debug)]
pub struct IndexWriter {
    pub(super) conn: Connection,
    pub(super) topics: Option<TopicSet>,
    _lock: File,
}

impl IndexWriter {
    /// Opens or creates the index of the archive at `root`. An index of another version or
    /// another archive, and one SQLite cannot read, is replaced by an empty one.
    pub fn open(path: &Path, root: &Path) -> Result<Self> {
        check_trigram()?;
        let lock = lock(path)?;
        Ok(Self {
            conn: open_for_writing(path, root)?,
            topics: None,
            _lock: lock,
        })
    }

    /// The same with an empty index, for a rebuild.
    pub fn create(path: &Path, root: &Path) -> Result<Self> {
        check_trigram()?;
        let lock = lock(path)?;
        delete_index(path)?;
        Ok(Self {
            conn: open_for_writing(path, root)?,
            topics: None,
            _lock: lock,
        })
    }

    pub(super) fn transaction(&mut self) -> Result<Transaction<'_>> {
        Ok(self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?)
    }

    pub(super) fn chat_rows(&self) -> Result<BTreeMap<i64, ChatRow>> {
        let mut statement = self
            .conn
            .prepare("SELECT chat_id, title, username, folder, reconciling FROM chats")?;
        let rows = statement.query_map([], |row| {
            Ok((
                row.get(0)?,
                ChatRow {
                    title: row.get(1)?,
                    username: row.get(2)?,
                    folder: row.get(3)?,
                    reconciling: row.get(4)?,
                },
            ))
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub(super) fn marks(&self, chat_id: i64) -> Result<BTreeMap<String, PartMark>> {
        let mut statement = self.conn.prepare_cached(
            "SELECT part, offset, size, mtime_ns, head_crc, tail_crc FROM marks WHERE chat_id = ?1",
        )?;
        let rows = statement.query_map([chat_id], |row| {
            let part: String = row.get(0)?;
            Ok((
                part.clone(),
                PartMark {
                    part,
                    offset: row.get(1)?,
                    size: row.get(2)?,
                    mtime_ns: row.get(3)?,
                    head_crc: row.get(4)?,
                    tail_crc: row.get(5)?,
                },
            ))
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub(super) fn indexed_count(&self) -> Result<u64> {
        Ok(self
            .conn
            .query_row("SELECT COALESCE(SUM(messages), 0) FROM chats", [], |row| {
                row.get(0)
            })?)
    }

    pub(super) fn upsert_chat(&mut self, chat_id: i64, row: &ChatRow) -> Result<()> {
        self.conn.execute(
            "INSERT INTO chats (chat_id, title, username, folder) VALUES (?1, ?2, ?3, ?4) \
             ON CONFLICT (chat_id) DO UPDATE SET title = excluded.title, \
             username = excluded.username, folder = excluded.folder",
            params![chat_id, row.title, row.username, row.folder],
        )?;
        Ok(())
    }

    pub(super) fn set_status(&mut self, ready: bool, total: u64, updated_at: &str) -> Result<()> {
        let tx = self.transaction()?;
        for (key, value) in [
            ("state", if ready { "ready" } else { "building" }),
            ("total", &total.to_string()),
            ("updated_at", updated_at),
        ] {
            tx.execute(
                "INSERT INTO meta (key, value) VALUES (?1, ?2) \
                 ON CONFLICT (key) DO UPDATE SET value = excluded.value",
                [key, value],
            )?;
        }
        Ok(tx.commit()?)
    }

    /// Applies records and watermarks in one transaction.
    pub(super) fn apply(
        &mut self,
        chat_id: i64,
        records: &[Record],
        marks: &[PartMark],
    ) -> Result<()> {
        let topics = self.topics.take();
        let outcome = self.apply_with(chat_id, records, marks, topics.as_ref());
        self.topics = topics;
        outcome
    }

    fn apply_with(
        &mut self,
        chat_id: i64,
        records: &[Record],
        marks: &[PartMark],
        topics: Option<&TopicSet>,
    ) -> Result<()> {
        let tx = self.transaction()?;
        let generation = generation(&tx, chat_id)?;
        let reconciling: bool = tx.query_row(
            "SELECT reconciling FROM chats WHERE chat_id = ?1",
            [chat_id],
            |row| row.get(0),
        )?;
        let newest: i64 = tx.query_row(
            "SELECT COALESCE(MAX(msg_id), 0) FROM messages WHERE chat_id = ?1",
            [chat_id],
            |row| row.get(0),
        )?;
        let mut batch = Batch {
            tx: &tx,
            chat_id,
            generation,
            topics,
            chat: topics
                .filter(|topics| topics.uses_chat_selectors())
                .map(|_| chat_choice(&tx, chat_id))
                .transpose()?,
            fresh: Vec::new(),
            text_changed: false,
        };
        let mut change = 0;
        for record in records {
            change += match record {
                Record::Message(message) => batch.message(message)?,
                Record::Edit(edit) => batch.edit(edit).map(|()| 0)?,
                Record::Delete(delete) => batch.delete(delete)?,
                Record::MediaSaved(_) => 0,
            };
        }
        let (fresh, text_changed) = (std::mem::take(&mut batch.fresh), batch.text_changed);
        drop(batch);
        if text_changed && topics.is_none() {
            tx.execute("DELETE FROM meta WHERE key = 'topics_hash'", [])?;
        }
        if !reconciling {
            if fresh.iter().any(|msg_id| *msg_id <= newest) {
                threads::recompute(&tx, chat_id)?;
            } else {
                threads::attach(&tx, chat_id, &fresh)?;
            }
        }
        for mark in marks {
            tx.prepare_cached(
                "INSERT INTO marks (chat_id, part, offset, size, mtime_ns, head_crc, tail_crc) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7) ON CONFLICT (chat_id, part) DO UPDATE SET \
                 offset = excluded.offset, size = excluded.size, mtime_ns = excluded.mtime_ns, \
                 head_crc = excluded.head_crc, tail_crc = excluded.tail_crc",
            )?
            .execute(params![
                chat_id,
                mark.part,
                mark.offset,
                mark.size,
                mark.mtime_ns,
                mark.head_crc,
                mark.tail_crc
            ])?;
        }
        add_messages(&tx, chat_id, change)?;
        Ok(tx.commit()?)
    }

    /// Forgets messages below `floor_id` and the watermarks of parts that are gone.
    pub(super) fn forget_trimmed(
        &mut self,
        chat_id: i64,
        floor_id: i64,
        parts: &[String],
    ) -> Result<()> {
        let tx = self.transaction()?;
        let visible: i64 = tx.query_row(
            "SELECT COUNT(*) FROM messages WHERE chat_id = ?1 AND msg_id < ?2 \
             AND deleted = 0 AND service IS NULL",
            [chat_id, floor_id],
            |row| row.get(0),
        )?;
        for table in ["messages", "pending"] {
            tx.execute(
                &format!("DELETE FROM {table} WHERE chat_id = ?1 AND msg_id < ?2"),
                [chat_id, floor_id],
            )?;
        }
        for part in parts {
            tx.execute(
                "DELETE FROM marks WHERE chat_id = ?1 AND part = ?2",
                params![chat_id, part],
            )?;
        }
        add_messages(&tx, chat_id, -visible)?;
        threads::recompute(&tx, chat_id)?;
        Ok(tx.commit()?)
    }

    pub(super) fn drop_chat(&mut self, chat_id: i64) -> Result<()> {
        let tx = self.transaction()?;
        for table in ["messages", "pending", "marks", "chats"] {
            tx.execute(
                &format!("DELETE FROM {table} WHERE chat_id = ?1"),
                [chat_id],
            )?;
        }
        Ok(tx.commit()?)
    }

    pub(super) fn begin_reconcile(&mut self, chat_id: i64) -> Result<()> {
        let tx = self.transaction()?;
        tx.execute(
            "UPDATE chats SET gen = gen + 1, reconciling = 1 WHERE chat_id = ?1",
            [chat_id],
        )?;
        tx.execute("DELETE FROM marks WHERE chat_id = ?1", [chat_id])?;
        Ok(tx.commit()?)
    }

    pub(super) fn finish_reconcile(&mut self, chat_id: i64) -> Result<()> {
        let tx = self.transaction()?;
        let generation = generation(&tx, chat_id)?;
        for table in ["messages", "pending"] {
            tx.execute(
                &format!("DELETE FROM {table} WHERE chat_id = ?1 AND gen <> ?2"),
                [chat_id, generation],
            )?;
        }
        tx.execute(
            "UPDATE chats SET reconciling = 0, messages = (SELECT COUNT(*) FROM messages \
             WHERE chat_id = ?1 AND deleted = 0 AND service IS NULL) WHERE chat_id = ?1",
            [chat_id],
        )?;
        threads::recompute(&tx, chat_id)?;
        Ok(tx.commit()?)
    }
}

fn lock(path: &Path) -> Result<File> {
    let io = |action, path: &Path, source| KnowledgeError::Io {
        action,
        path: path.to_path_buf(),
        source,
    };
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder).map_err(|error| io("create", folder, error))?;
    }
    let lock_path: PathBuf = path.with_extension("lock");
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(&lock_path)
        .map_err(|error| io("open", &lock_path, error))?;
    match file.try_lock() {
        Ok(()) => Ok(file),
        Err(TryLockError::WouldBlock) => Err(KnowledgeError::Busy),
        Err(TryLockError::Error(error)) => Err(io("lock", &lock_path, error)),
    }
}

fn generation(tx: &Transaction<'_>, chat_id: i64) -> rusqlite::Result<i64> {
    tx.query_row("SELECT gen FROM chats WHERE chat_id = ?1", [chat_id], |r| {
        r.get(0)
    })
}

fn add_messages(tx: &Transaction<'_>, chat_id: i64, change: i64) -> rusqlite::Result<()> {
    if change != 0 {
        tx.execute(
            "UPDATE chats SET messages = messages + ?1 WHERE chat_id = ?2",
            [change, chat_id],
        )?;
    }
    Ok(())
}

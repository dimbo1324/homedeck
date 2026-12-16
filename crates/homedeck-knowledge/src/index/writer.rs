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

use homedeck_chats::record::{DeleteRecord, EditRecord, MessageRecord, Record};
use homedeck_chats::textnorm::search_key;
use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior, params};

use super::cursor::PartMark;
use super::reader::ChatChoice;
use super::schema::{check_trigram, delete_index, open_for_writing};
use crate::dupes::dup_key;
use crate::error::{KnowledgeError, Result};
use crate::threads;
use crate::topics::TopicSet;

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

/// SQLite text functions stop at NUL, so it never reaches the file.
fn clean(text: &str) -> String {
    text.replace('\0', "")
}

fn has_link(folded: &str) -> bool {
    ["http://", "https://", "t.me/", "www."]
        .iter()
        .any(|mark| folded.contains(mark))
}

/// An edit or a deletion that came before its message.
struct Waiting {
    is_delete: bool,
    ver: i64,
    text: String,
    media_type: Option<String>,
}

struct Batch<'a> {
    tx: &'a Transaction<'a>,
    chat_id: i64,
    generation: i64,
    topics: Option<&'a TopicSet>,
    chat: Option<ChatChoice>,
    fresh: Vec<i64>,
    text_changed: bool,
}

pub(super) fn chat_choice(tx: &Transaction<'_>, chat_id: i64) -> rusqlite::Result<ChatChoice> {
    tx.query_row(
        "SELECT title, username, folder FROM chats WHERE chat_id = ?1",
        [chat_id],
        |row| {
            Ok(ChatChoice {
                chat_id,
                title: row.get(0)?,
                username: row.get(1)?,
                folder: row.get(2)?,
                messages: 0,
            })
        },
    )
}

impl Batch<'_> {
    fn pending(&self, msg_id: i64) -> rusqlite::Result<Option<Waiting>> {
        self.tx
            .prepare_cached(
                "SELECT kind, ver, text, media_type FROM pending \
                 WHERE chat_id = ?1 AND msg_id = ?2 AND gen = ?3",
            )?
            .query_row([self.chat_id, msg_id, self.generation], |row| {
                Ok(Waiting {
                    is_delete: row.get::<_, String>(0)? == "delete",
                    ver: row.get(1)?,
                    text: row.get(2)?,
                    media_type: row.get(3)?,
                })
            })
            .optional()
    }

    /// Returns the change in the number of visible messages.
    fn message(&mut self, message: &MessageRecord) -> rusqlite::Result<i64> {
        let mut text = clean(&message.text);
        let mut ver = message.edit_date.map_or(0, |date| date.0);
        let mut edited = message.edit_date.is_some();
        let mut deleted = false;
        let mut media_type = message.media.as_ref().map(|media| media.kind.clone());
        let waiting = self.pending(message.msg_id)?;
        if let Some(waiting) = waiting {
            if waiting.is_delete {
                deleted = true;
            } else if waiting.ver >= ver {
                (text, ver, edited) = (waiting.text, waiting.ver, true);
                media_type = waiting.media_type.or(media_type);
            }
            self.tx
                .prepare_cached("DELETE FROM pending WHERE chat_id = ?1 AND msg_id = ?2")?
                .execute([self.chat_id, message.msg_id])?;
        }
        let folded = search_key(&text);
        let values = params![
            self.chat_id,
            message.msg_id,
            message.date.0,
            ver,
            edited,
            deleted,
            message.sender_id,
            message.reply_to_msg_id,
            message.topic_id,
            message.grouped_id,
            message.forwarded,
            message.service,
            media_type,
            has_link(&folded),
            text.chars().count() as i64,
            self.generation,
            text,
            folded,
            dup_key(&folded),
        ];
        let inserted = self
            .tx
            .prepare_cached(
                "INSERT INTO messages (chat_id, msg_id, date, ver, edited, deleted, sender_id, \
                 reply_to, topic_id, grouped_id, forwarded, service, media_type, has_link, \
                 text_len, gen, text, folded, dup_key) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, \
                 ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19) ON CONFLICT (chat_id, msg_id) DO NOTHING",
            )?
            .execute(values)?;
        if inserted > 0 {
            self.fresh.push(message.msg_id);
            self.set_hits(message.msg_id, &folded, text.chars().count())?;
            return Ok(i64::from(!deleted && message.service.is_none()));
        }
        // Met again: a reconcile takes everything anew, otherwise only a later edit counts and
        // a deletion seen before stays.
        let updated = self
            .tx
            .prepare_cached(
                "UPDATE messages SET date = ?3, ver = ?4, edited = ?5, \
                 deleted = CASE WHEN gen = ?16 THEN max(deleted, ?6) ELSE ?6 END, \
                 sender_id = ?7, reply_to = ?8, topic_id = ?9, grouped_id = ?10, \
                 forwarded = ?11, service = ?12, media_type = ?13, has_link = ?14, \
                 text_len = ?15, gen = ?16, text = ?17, \
                 folded = ?18, dup_key = ?19 \
                 WHERE chat_id = ?1 AND msg_id = ?2 AND (gen <> ?16 OR ver < ?4)",
            )?
            .execute(values)?;
        if updated > 0 {
            self.set_hits(message.msg_id, &folded, text.chars().count())?;
        }
        Ok(0)
    }

    fn set_hits(&mut self, msg_id: i64, folded: &str, text_len: usize) -> rusqlite::Result<()> {
        let Some(topics) = self.topics else {
            self.text_changed = true;
            return Ok(());
        };
        let id: i64 = self
            .tx
            .prepare_cached("SELECT id FROM messages WHERE chat_id = ?1 AND msg_id = ?2")?
            .query_row([self.chat_id, msg_id], |row| row.get(0))?;
        self.tx
            .prepare_cached("DELETE FROM topic_hits WHERE message_id = ?1")?
            .execute([id])?;
        let mut insert = self
            .tx
            .prepare_cached("INSERT OR IGNORE INTO topic_hits (message_id, topic) VALUES (?1, ?2)")?;
        for topic in topics.matching(self.chat.as_ref(), folded, text_len) {
            insert.execute(params![id, topic])?;
        }
        Ok(())
    }

    fn is_current(&self, msg_id: i64) -> rusqlite::Result<bool> {
        self.tx
            .prepare_cached(
                "SELECT 1 FROM messages WHERE chat_id = ?1 AND msg_id = ?2 AND gen = ?3",
            )?
            .exists([self.chat_id, msg_id, self.generation])
    }

    fn edit(&mut self, edit: &EditRecord) -> rusqlite::Result<()> {
        let text = clean(&edit.text);
        let media_type = edit.media.as_ref().map(|media| media.kind.clone());
        if self.is_current(edit.msg_id)? {
            let folded = search_key(&text);
            let updated = self
                .tx
                .prepare_cached(
                    "UPDATE messages SET text = ?1, folded = ?2, ver = ?3, edited = 1, \
                     has_link = ?4, text_len = ?5, media_type = COALESCE(?6, media_type), \
                     dup_key = ?9 WHERE chat_id = ?7 AND msg_id = ?8 AND ver <= ?3",
                )?
                .execute(params![
                    text,
                    folded,
                    edit.edit_date.0,
                    has_link(&folded),
                    text.chars().count() as i64,
                    media_type,
                    self.chat_id,
                    edit.msg_id,
                    dup_key(&folded)
                ])?;
            if updated > 0 {
                self.set_hits(edit.msg_id, &folded, text.chars().count())?;
            }
            return Ok(());
        }
        self.tx
            .prepare_cached(
                "INSERT INTO pending (chat_id, msg_id, kind, ver, text, media_type, gen) \
                 VALUES (?1, ?2, 'edit', ?3, ?4, ?5, ?6) \
                 ON CONFLICT (chat_id, msg_id) DO UPDATE SET kind = 'edit', ver = excluded.ver, \
                 text = excluded.text, media_type = excluded.media_type, gen = excluded.gen \
                 WHERE pending.gen <> excluded.gen \
                 OR (pending.kind = 'edit' AND pending.ver <= excluded.ver)",
            )?
            .execute(params![
                self.chat_id,
                edit.msg_id,
                edit.edit_date.0,
                text,
                media_type,
                self.generation
            ])?;
        Ok(())
    }

    fn delete(&self, delete: &DeleteRecord) -> rusqlite::Result<i64> {
        let mut change = 0;
        for msg_id in &delete.msg_ids {
            if self.is_current(*msg_id)? {
                let hidden = self
                    .tx
                    .prepare_cached(
                        "UPDATE messages SET deleted = 1 \
                         WHERE chat_id = ?1 AND msg_id = ?2 AND deleted = 0 \
                         RETURNING service IS NULL",
                    )?
                    .query_row([self.chat_id, *msg_id], |row| row.get::<_, bool>(0))
                    .optional()?;
                change -= i64::from(hidden == Some(true));
                continue;
            }
            self.tx
                .prepare_cached(
                    "INSERT INTO pending (chat_id, msg_id, kind, ver, text, gen) \
                     VALUES (?1, ?2, 'delete', 0, '', ?3) \
                     ON CONFLICT (chat_id, msg_id) DO UPDATE SET kind = 'delete', ver = 0, \
                     text = '', media_type = NULL, gen = excluded.gen",
                )?
                .execute([self.chat_id, *msg_id, self.generation])?;
        }
        Ok(change)
    }
}

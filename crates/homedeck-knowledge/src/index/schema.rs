//! The schema and the opening of the index file.
//!
//! `messages` holds the text beside its folded key. `fts` is an external-content FTS5 table
//! over that key with the trigram tokenizer: it stores only the index, never a second copy,
//! and triggers keep it in step. The file is derived, so another version, another archive or
//! any damage throws it away.

use std::path::{Path, PathBuf};
use std::time::Duration;

use rusqlite::{Connection, OpenFlags, OptionalExtension};

use crate::error::{KnowledgeError, Result};

pub const SCHEMA_VERSION: i64 = 2;

const SCHEMA: &str = "
CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT NOT NULL) WITHOUT ROWID;
CREATE TABLE chats (
    chat_id INTEGER PRIMARY KEY,
    title TEXT NOT NULL,
    username TEXT,
    folder TEXT NOT NULL,
    gen INTEGER NOT NULL DEFAULT 0,
    reconciling INTEGER NOT NULL DEFAULT 0,
    messages INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE marks (
    chat_id INTEGER NOT NULL,
    part TEXT NOT NULL,
    offset INTEGER NOT NULL,
    size INTEGER NOT NULL,
    mtime_ns INTEGER NOT NULL,
    head_crc INTEGER NOT NULL,
    tail_crc INTEGER NOT NULL,
    PRIMARY KEY (chat_id, part)
) WITHOUT ROWID;
CREATE TABLE messages (
    id INTEGER PRIMARY KEY,
    chat_id INTEGER NOT NULL,
    msg_id INTEGER NOT NULL,
    date INTEGER NOT NULL,
    ver INTEGER NOT NULL,
    edited INTEGER NOT NULL,
    deleted INTEGER NOT NULL DEFAULT 0,
    sender_id INTEGER,
    reply_to INTEGER,
    topic_id INTEGER,
    grouped_id INTEGER,
    forwarded INTEGER NOT NULL DEFAULT 0,
    service TEXT,
    media_type TEXT,
    has_link INTEGER NOT NULL DEFAULT 0,
    text_len INTEGER NOT NULL DEFAULT 0,
    thread_id INTEGER,
    dup_key INTEGER,
    gen INTEGER NOT NULL,
    text TEXT NOT NULL,
    folded TEXT NOT NULL,
    UNIQUE (chat_id, msg_id)
);
CREATE INDEX messages_newest ON messages (date, msg_id, chat_id);
CREATE INDEX messages_chat_date ON messages (chat_id, date, msg_id);
CREATE INDEX messages_sender ON messages (sender_id, date) WHERE sender_id IS NOT NULL;
CREATE INDEX messages_reply ON messages (chat_id, reply_to) WHERE reply_to IS NOT NULL;
CREATE INDEX messages_thread ON messages (chat_id, thread_id);
CREATE INDEX messages_topic ON messages (chat_id, topic_id, msg_id) WHERE topic_id IS NOT NULL;
CREATE INDEX messages_dup ON messages (dup_key, date) WHERE dup_key IS NOT NULL;
CREATE TABLE topic_hits (
    message_id INTEGER NOT NULL REFERENCES messages (id) ON DELETE CASCADE,
    topic TEXT NOT NULL,
    PRIMARY KEY (topic, message_id)
) WITHOUT ROWID;
CREATE INDEX topic_hits_message ON topic_hits (message_id);
CREATE TABLE pending (
    chat_id INTEGER NOT NULL,
    msg_id INTEGER NOT NULL,
    kind TEXT NOT NULL,
    ver INTEGER NOT NULL,
    text TEXT NOT NULL,
    media_type TEXT,
    gen INTEGER NOT NULL,
    PRIMARY KEY (chat_id, msg_id)
) WITHOUT ROWID;
CREATE VIRTUAL TABLE fts USING fts5(
    folded, content='messages', content_rowid='id', tokenize='trigram'
);
CREATE TRIGGER messages_after_insert AFTER INSERT ON messages BEGIN
    INSERT INTO fts (rowid, folded) VALUES (new.id, new.folded);
END;
CREATE TRIGGER messages_after_delete AFTER DELETE ON messages BEGIN
    INSERT INTO fts (fts, rowid, folded) VALUES ('delete', old.id, old.folded);
END;
CREATE TRIGGER messages_after_update AFTER UPDATE OF folded ON messages BEGIN
    INSERT INTO fts (fts, rowid, folded) VALUES ('delete', old.id, old.folded);
    INSERT INTO fts (rowid, folded) VALUES (new.id, new.folded);
END;
";

/// [`KnowledgeError::NoTrigram`] when this SQLite lacks FTS5 or its trigram tokenizer.
pub fn check_trigram() -> Result<()> {
    probe_tokenizer("trigram")
}

fn probe_tokenizer(tokenizer: &str) -> Result<()> {
    Connection::open_in_memory()?
        .execute_batch(&format!(
            "CREATE VIRTUAL TABLE probe USING fts5(x, tokenize='{tokenizer}')"
        ))
        .map_err(|_| KnowledgeError::NoTrigram)
}

fn configure(conn: &Connection) -> rusqlite::Result<()> {
    conn.busy_timeout(Duration::from_secs(5))?;
    conn.pragma_update(None, "foreign_keys", true)
}

fn version(conn: &Connection) -> rusqlite::Result<i64> {
    conn.pragma_query_value(None, "user_version", |row| row.get(0))
}

/// The archive an index was built from.
fn indexed_root(conn: &Connection) -> rusqlite::Result<Option<String>> {
    conn.query_row("SELECT value FROM meta WHERE key = 'root'", [], |row| {
        row.get(0)
    })
    .optional()
}

/// Opens the index of `root` for writing. The caller holds the writer's lock.
pub(super) fn open_for_writing(path: &Path, root: &Path) -> Result<Connection> {
    let root = root.to_string_lossy();
    if path.exists() {
        match open_current(path, &root) {
            Ok(Some(conn)) => return Ok(conn),
            Ok(None) | Err(_) => delete_index(path)?,
        }
    }
    let conn = Connection::open(path)?;
    configure(&conn)?;
    conn.pragma_update(None, "journal_mode", "WAL")?;
    conn.pragma_update(None, "synchronous", "NORMAL")?;
    conn.execute_batch(&format!("BEGIN; {SCHEMA}"))?;
    conn.execute("INSERT INTO meta (key, value) VALUES ('root', ?1)", [&root])?;
    conn.pragma_update(None, "user_version", SCHEMA_VERSION)?;
    conn.execute_batch("COMMIT")?;
    Ok(conn)
}

fn open_current(path: &Path, root: &str) -> Result<Option<Connection>> {
    let conn = Connection::open(path)?;
    configure(&conn)?;
    if version(&conn)? != SCHEMA_VERSION || indexed_root(&conn)?.as_deref() != Some(root) {
        return Ok(None);
    }
    conn.pragma_update(None, "synchronous", "NORMAL")?;
    conn.query_row("SELECT count(*) FROM chats", [], |_| Ok(()))?;
    Ok(Some(conn))
}

/// `None` when there is no index, or one of another version that only a writer may replace.
pub(super) fn open_for_reading(path: &Path) -> Result<Option<Connection>> {
    if !path.is_file() {
        return Ok(None);
    }
    let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let conn = Connection::open_with_flags(path, flags)?;
    configure(&conn)?;
    Ok((version(&conn)? == SCHEMA_VERSION).then_some(conn))
}

pub(super) fn delete_index(path: &Path) -> Result<()> {
    for suffix in ["", "-wal", "-shm"] {
        let mut name = path.as_os_str().to_os_string();
        name.push(suffix);
        homedeck_chats::fileio::unlink_file(&PathBuf::from(name), true)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_trigram_tokenizer_is_reported_clearly() {
        let error = probe_tokenizer("no_such_tokenizer").expect_err("unknown");
        assert!(matches!(error, KnowledgeError::NoTrigram));
        assert!(error.to_string().contains("trigram"));
    }
}

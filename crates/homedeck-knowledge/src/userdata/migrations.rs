//! Numbered, forward-only migrations of `knowledge.sqlite`, each in its own transaction and
//! recorded in `schema_version` (the way `homedeck-storage` does it). A file written by a newer
//! homedeck is refused, never changed, and nothing here deletes or rewrites what exists.

use rusqlite::{Connection, TransactionBehavior};

use super::UserDataError;

const BASE: &str = "
CREATE TABLE schema_version (version INTEGER PRIMARY KEY, applied_at INTEGER NOT NULL);
CREATE TABLE notes (
    id TEXT PRIMARY KEY,
    pack_id TEXT NOT NULL DEFAULT 'live',
    title TEXT NOT NULL,
    body TEXT NOT NULL,
    tags TEXT NOT NULL DEFAULT '[]',
    topic TEXT,
    valid_from INTEGER,
    valid_to INTEGER,
    origin TEXT NOT NULL,
    conversation_id TEXT,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
);
CREATE TABLE note_sources (
    note_id TEXT NOT NULL REFERENCES notes (id) ON DELETE CASCADE,
    chat_id INTEGER NOT NULL,
    msg_id INTEGER NOT NULL,
    PRIMARY KEY (note_id, chat_id, msg_id)
) WITHOUT ROWID;
CREATE TABLE saved_queries (
    id TEXT PRIMARY KEY,
    title TEXT NOT NULL,
    query TEXT NOT NULL,
    filters TEXT NOT NULL DEFAULT '{}',
    created_at INTEGER NOT NULL
);
CREATE TABLE labels (
    chat_id INTEGER NOT NULL,
    msg_id INTEGER NOT NULL,
    label TEXT NOT NULL CHECK (label IN ('useful', 'noise')),
    topic TEXT,
    created_at INTEGER NOT NULL,
    PRIMARY KEY (chat_id, msg_id)
) WITHOUT ROWID;
";

/// The trigram table over what notes say, kept in step by triggers; the notes that exist
/// when it is added are indexed with it.
const NOTES_FTS: &str = "
CREATE VIRTUAL TABLE notes_fts USING fts5(
    title, body, content='notes', content_rowid='rowid', tokenize='trigram'
);
CREATE TRIGGER notes_after_insert AFTER INSERT ON notes BEGIN
    INSERT INTO notes_fts (rowid, title, body) VALUES (new.rowid, new.title, new.body);
END;
CREATE TRIGGER notes_after_delete AFTER DELETE ON notes BEGIN
    INSERT INTO notes_fts (notes_fts, rowid, title, body)
    VALUES ('delete', old.rowid, old.title, old.body);
END;
CREATE TRIGGER notes_after_update AFTER UPDATE OF title, body ON notes BEGIN
    INSERT INTO notes_fts (notes_fts, rowid, title, body)
    VALUES ('delete', old.rowid, old.title, old.body);
    INSERT INTO notes_fts (rowid, title, body) VALUES (new.rowid, new.title, new.body);
END;
INSERT INTO notes_fts (notes_fts) VALUES ('rebuild');
";

pub(super) const MIGRATIONS: &[(i64, &str)] = &[(1, BASE), (2, NOTES_FTS)];

pub(super) fn latest() -> i64 {
    MIGRATIONS.last().map_or(0, |(version, _)| *version)
}

pub(super) fn current(conn: &Connection) -> rusqlite::Result<i64> {
    let has_table: bool = conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'schema_version')",
        [],
        |row| row.get(0),
    )?;
    if !has_table {
        return Ok(0);
    }
    conn.query_row(
        "SELECT COALESCE(MAX(version), 0) FROM schema_version",
        [],
        |row| row.get(0),
    )
}

/// Applies every migration up to `target` that is not applied yet.
pub(super) fn migrate_to(
    conn: &mut Connection,
    target: i64,
    now: i64,
) -> Result<(), UserDataError> {
    if current(conn)? > latest() {
        return Err(UserDataError::TooNew {
            found: current(conn)?,
            known: latest(),
        });
    }
    for (version, sql) in MIGRATIONS.iter().filter(|(version, _)| *version <= target) {
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        if current(&tx)? >= *version {
            continue;
        }
        tx.execute_batch(sql)?;
        tx.execute(
            "INSERT INTO schema_version (version, applied_at) VALUES (?1, ?2)",
            [*version, now],
        )?;
        tx.commit()?;
    }
    Ok(())
}

pub(super) fn migrate(conn: &mut Connection, now: i64) -> Result<(), UserDataError> {
    migrate_to(conn, latest(), now)
}

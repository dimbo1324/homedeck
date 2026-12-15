//! `conversations.sqlite`: the user's own conversations. It is never derived from anything and
//! never shares a file with the search index.

mod conversations;
pub mod sent_log;

use std::path::Path;

use rusqlite::Connection;

use crate::error::{AssistantError, Result};

pub use conversations::{
    ConversationInfo, StoredTurn, TurnRole, TurnStatus, valid_conversation_id,
};

pub const SCHEMA_VERSION: i64 = 1;

/// `<data_dir>/assistant/conversations.sqlite`.
pub fn conversations_path(data_dir: &Path) -> std::path::PathBuf {
    data_dir.join("assistant").join("conversations.sqlite")
}

/// `<data_dir>/assistant/sent/`, the folder of the sent log.
pub fn sent_log_dir(data_dir: &Path) -> std::path::PathBuf {
    data_dir.join("assistant").join("sent")
}

const SCHEMA: &str = "
CREATE TABLE schema_version (version INTEGER PRIMARY KEY, applied_at INTEGER NOT NULL);
CREATE TABLE conversations (
    id TEXT PRIMARY KEY, title TEXT NOT NULL,
    profile_id TEXT NOT NULL, model TEXT NOT NULL,
    created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL,
    archived INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE turns (
    id INTEGER PRIMARY KEY,
    conversation_id TEXT NOT NULL REFERENCES conversations(id) ON DELETE CASCADE,
    seq INTEGER NOT NULL,
    role TEXT NOT NULL CHECK (role IN ('user', 'assistant', 'tool')),
    blocks TEXT NOT NULL,
    status TEXT NOT NULL DEFAULT 'ok' CHECK (status IN ('ok', 'cancelled', 'error')),
    input_tokens INTEGER, output_tokens INTEGER,
    created_at INTEGER NOT NULL,
    UNIQUE (conversation_id, seq)
);
CREATE TABLE pseudonyms (
    conversation_id TEXT NOT NULL REFERENCES conversations(id) ON DELETE CASCADE,
    alias TEXT NOT NULL, sender_id INTEGER NOT NULL,
    PRIMARY KEY (conversation_id, alias)
) WITHOUT ROWID;
CREATE TABLE citations (
    turn_id INTEGER NOT NULL REFERENCES turns(id) ON DELETE CASCADE,
    chat_id INTEGER NOT NULL, msg_id INTEGER NOT NULL, verified INTEGER NOT NULL,
    PRIMARY KEY (turn_id, chat_id, msg_id)
) WITHOUT ROWID;
";

pub struct ConversationStore {
    conn: Connection,
}

impl ConversationStore {
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(folder) = path
            .parent()
            .filter(|folder| !folder.as_os_str().is_empty())
        {
            std::fs::create_dir_all(folder)
                .map_err(|error| AssistantError::io("create", folder, error))?;
        }
        Self::prepare(Connection::open(path)?)
    }

    pub fn open_in_memory() -> Result<Self> {
        Self::prepare(Connection::open_in_memory()?)
    }

    fn prepare(conn: Connection) -> Result<Self> {
        conn.execute_batch("PRAGMA foreign_keys = ON; PRAGMA journal_mode = WAL;")?;
        let version: i64 = conn
            .query_row(
                "SELECT COALESCE((SELECT MAX(version) FROM schema_version), 0)",
                [],
                |row| row.get(0),
            )
            .unwrap_or(0);
        if version > SCHEMA_VERSION {
            return Err(AssistantError::Invalid(
                "the conversations were written by a newer homedeck".to_string(),
            ));
        }
        if version < 1 {
            conn.execute_batch(SCHEMA)?;
            conn.execute(
                "INSERT INTO schema_version (version, applied_at) VALUES (?1, ?2)",
                (SCHEMA_VERSION, homedeck_core::time::unix_timestamp_now()),
            )?;
        }
        Ok(Self { conn })
    }
}

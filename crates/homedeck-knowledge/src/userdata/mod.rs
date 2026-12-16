//! What the user keeps (guide §9.10): notes with the messages they stand on, saved queries
//! and "useful / noise" labels, in `knowledge.sqlite`.
//!
//! Unlike the search index this is the truth, not a cache: the file is never deleted or
//! rebuilt automatically, and its migrations only go forward. The clock is never read here;
//! every time is handed in.

mod labels;
mod migrations;
mod notes;
mod saved;

use std::path::{Path, PathBuf};
use std::time::Duration;

use rusqlite::Connection;

pub use labels::{Label, LabelRow};
pub use notes::{
    LIVE_PACK, MAX_BODY_CHARS, MAX_NOTE_LIMIT, MAX_SOURCES, MAX_TAGS, MAX_TITLE_CHARS, Note,
    NoteHit, NoteOrigin, NoteSearch, NoteSource, NoteWrite,
};
pub use saved::SavedQuery;

pub const FILE_NAME: &str = "knowledge.sqlite";

/// `<data_dir>/knowledge/knowledge.sqlite`.
pub fn user_data_path(data_dir: &Path) -> PathBuf {
    data_dir.join("knowledge").join(FILE_NAME)
}

#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum UserDataError {
    #[error("the notes database failed: {0}")]
    Database(#[from] rusqlite::Error),

    #[error("cannot create {}: {source}", path.display())]
    Create {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    #[error(
        "knowledge.sqlite was written by a newer homedeck (schema {found}, this one knows {known})"
    )]
    TooNew { found: i64, known: i64 },

    #[error("{0}")]
    Invalid(String),

    #[error("there is no such note or query")]
    NotFound,
}

pub type Result<T, E = UserDataError> = std::result::Result<T, E>;

#[derive(Debug)]
pub struct UserData {
    conn: Connection,
}

impl UserData {
    /// Opens the file, creating it and applying the migrations it lacks. `now` stamps the
    /// migrations that run.
    pub fn open(path: &Path, now: i64) -> Result<Self> {
        if let Some(folder) = path.parent() {
            std::fs::create_dir_all(folder).map_err(|source| UserDataError::Create {
                path: folder.to_path_buf(),
                source,
            })?;
        }
        Self::with_connection(Connection::open(path)?, now)
    }

    pub fn open_in_memory(now: i64) -> Result<Self> {
        Self::with_connection(Connection::open_in_memory()?, now)
    }

    fn with_connection(mut conn: Connection, now: i64) -> Result<Self> {
        conn.busy_timeout(Duration::from_secs(5))?;
        conn.pragma_update(None, "foreign_keys", true)?;
        // A journal mode that cannot be switched leaves rollback mode, which still works.
        let _ = conn.pragma_update(None, "journal_mode", "WAL");
        migrations::migrate(&mut conn, now)?;
        Ok(Self { conn })
    }

    pub fn schema_version(&self) -> Result<i64> {
        Ok(migrations::current(&self.conn)?)
    }
}

#[cfg(test)]
mod tests;

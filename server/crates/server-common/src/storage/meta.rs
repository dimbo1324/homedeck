use std::collections::BTreeMap;
use std::path::Path;

use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use super::{StorageError, write_atomic};

/// What a part's archive holds, as far as a switch is concerned.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ArchiveState {
    /// Nothing written yet: a folder the script made.
    Empty,
    /// A switch is copying into it. Only copies are in it, so a switch may start it again.
    Copying,
    /// The copy is complete; the registry has not named this part yet.
    Copied,
    /// The collector writes to it, or did: it may hold messages of its own.
    Live,
}

impl ArchiveState {
    /// Whether a switch may rewrite the archive of the part: it holds only what a switch put
    /// there, or nothing.
    pub fn is_rewritable(self) -> bool {
        matches!(self, Self::Empty | Self::Copying | Self::Copied)
    }
}

/// What one chat has in a part: message ids and dates, no titles and no names.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChatSpan {
    pub first_id: i64,
    pub last_id: i64,
    pub first_date: Option<Timestamp>,
    pub last_date: Option<Timestamp>,
}

/// `part.json`: readable without the system.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PartMeta {
    pub number: u32,
    pub installation: String,
    pub opened_at: Timestamp,
    pub sealed_at: Option<Timestamp>,
    pub archive: ArchiveState,
    #[serde(default)]
    pub chats: BTreeMap<i64, ChatSpan>,
}

impl PartMeta {
    pub fn new(number: u32, installation: &str, opened_at: Timestamp) -> Self {
        Self {
            number,
            installation: installation.to_string(),
            opened_at,
            sealed_at: None,
            archive: ArchiveState::Empty,
            chats: BTreeMap::new(),
        }
    }

    pub fn read(path: &Path) -> Result<Self, StorageError> {
        let raw = std::fs::read(path).map_err(|source| StorageError::Read {
            path: path.to_path_buf(),
            source,
        })?;
        serde_json::from_slice(&raw).map_err(|error| StorageError::Invalid {
            path: path.to_path_buf(),
            reason: error.to_string(),
        })
    }

    pub fn write(&self, path: &Path) -> Result<(), StorageError> {
        let mut bytes = serde_json::to_vec_pretty(self).map_err(|error| StorageError::Invalid {
            path: path.to_path_buf(),
            reason: error.to_string(),
        })?;
        bytes.push(b'\n');
        write_atomic(path, &bytes)
    }
}

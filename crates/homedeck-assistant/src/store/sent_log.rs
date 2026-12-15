//! The record of what was sent to a provider: every request body, without the key, one file
//! per request under `<root>/<conversation>/<n>.json`. It is what the user reads to see that
//! no names went out and that secrets were masked.

use std::fs;
use std::path::{Path, PathBuf};

use homedeck_ai::chat::ChatRequest;
use serde::{Deserialize, Serialize};

use super::conversations::valid_conversation_id;
use crate::error::{AssistantError, Result};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SentEntry {
    pub n: u32,
    pub user_turn: i64,
    pub created_at: i64,
    pub request: ChatRequest,
}

#[derive(Debug, Clone)]
pub struct SentLog {
    root: PathBuf,
}

impl SentLog {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    fn folder(&self, conversation: &str) -> Result<PathBuf> {
        if !valid_conversation_id(conversation) {
            return Err(AssistantError::NoConversation(conversation.to_string()));
        }
        Ok(self.root.join(conversation))
    }

    fn numbers(folder: &Path) -> Vec<u32> {
        let Ok(entries) = fs::read_dir(folder) else {
            return Vec::new();
        };
        let mut numbers: Vec<u32> = entries
            .flatten()
            .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
            .filter_map(|entry| {
                let name = entry.file_name().into_string().ok()?;
                name.strip_suffix(".json")?.parse().ok()
            })
            .collect();
        numbers.sort_unstable();
        numbers
    }

    /// Writes the request about to leave and returns its number in the conversation.
    pub fn record(
        &self,
        conversation: &str,
        user_turn: i64,
        now: i64,
        request: &ChatRequest,
    ) -> Result<u32> {
        let folder = self.folder(conversation)?;
        fs::create_dir_all(&folder)
            .map_err(|error| AssistantError::io("create", &folder, error))?;
        let n = Self::numbers(&folder).last().copied().unwrap_or(0) + 1;
        let entry = SentEntry {
            n,
            user_turn,
            created_at: now,
            request: request.clone(),
        };
        let file = folder.join(format!("{n}.json"));
        let bytes = serde_json::to_vec_pretty(&entry).map_err(|source| AssistantError::Json {
            path: file.clone(),
            source,
        })?;
        fs::write(&file, bytes).map_err(|error| AssistantError::io("write", &file, error))?;
        Ok(n)
    }

    pub fn entries(&self, conversation: &str) -> Result<Vec<SentEntry>> {
        let folder = self.folder(conversation)?;
        let mut entries = Vec::new();
        for n in Self::numbers(&folder) {
            let file = folder.join(format!("{n}.json"));
            if let Ok(bytes) = fs::read(&file)
                && let Ok(entry) = serde_json::from_slice(&bytes)
            {
                entries.push(entry);
            }
        }
        Ok(entries)
    }

    pub fn remove_conversation(&self, conversation: &str) -> Result<()> {
        let folder = self.folder(conversation)?;
        match fs::remove_dir_all(&folder) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(AssistantError::io("delete", &folder, error)),
        }
    }

    /// Deletes everything.
    pub fn clear(&self) -> Result<()> {
        match fs::remove_dir_all(&self.root) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(AssistantError::io("delete", &self.root, error)),
        }
    }

    /// Drops what is older than `retention_days`, then the oldest until the log fits.
    pub fn prune(&self, retention_days: u32, max_bytes: u64, now: i64) -> Result<u64> {
        let mut files: Vec<(i64, u64, PathBuf)> = Vec::new();
        let Ok(folders) = fs::read_dir(&self.root) else {
            return Ok(0);
        };
        for folder in folders.flatten() {
            let Ok(kind) = folder.file_type() else {
                continue;
            };
            if !kind.is_dir() {
                continue;
            }
            for file in fs::read_dir(folder.path()).into_iter().flatten().flatten() {
                let Ok(meta) = file.metadata() else { continue };
                if !meta.is_file() {
                    continue;
                }
                let modified = meta
                    .modified()
                    .ok()
                    .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
                    .map_or(now, |age| i64::try_from(age.as_secs()).unwrap_or(now));
                files.push((modified, meta.len(), file.path()));
            }
        }
        files.sort();
        let cutoff = now - i64::from(retention_days) * 86_400;
        let mut total: u64 = files.iter().map(|file| file.1).sum();
        let mut removed = 0;
        for (modified, size, path) in files {
            if modified >= cutoff && total <= max_bytes {
                break;
            }
            if fs::remove_file(&path).is_ok() {
                total = total.saturating_sub(size);
                removed += 1;
                if let Some(folder) = path.parent() {
                    let _ = fs::remove_dir(folder);
                }
            }
        }
        Ok(removed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use homedeck_ai::chat::ChatMessage;

    const ID: &str = "0123456789abcdef0123456789abcdef";

    fn request(text: &str) -> ChatRequest {
        ChatRequest {
            model: "demo".to_string(),
            system: "s".to_string(),
            messages: vec![ChatMessage::user_text(text)],
            tools: Vec::new(),
            max_output_tokens: 10,
            temperature: None,
        }
    }

    #[test]
    fn requests_are_numbered_and_read_back_exactly() {
        let dir = tempfile::tempdir().unwrap();
        let log = SentLog::new(dir.path());
        assert_eq!(log.record(ID, 1, 100, &request("one")).unwrap(), 1);
        assert_eq!(log.record(ID, 1, 101, &request("two")).unwrap(), 2);
        let entries = log.entries(ID).unwrap();
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[1].request, request("two"));
        assert_eq!(entries[0].user_turn, 1);
    }

    #[test]
    fn a_conversation_id_cannot_leave_the_folder() {
        let dir = tempfile::tempdir().unwrap();
        let log = SentLog::new(dir.path().join("sent"));
        for bad in ["../escape", "..", "a/b", ""] {
            assert!(log.record(bad, 1, 1, &request("x")).is_err(), "{bad}");
            assert!(log.entries(bad).is_err());
            assert!(log.remove_conversation(bad).is_err());
        }
    }

    #[test]
    fn deleting_a_conversation_removes_its_sent_log() {
        let dir = tempfile::tempdir().unwrap();
        let log = SentLog::new(dir.path());
        log.record(ID, 1, 1, &request("x")).unwrap();
        log.remove_conversation(ID).unwrap();
        assert!(!dir.path().join(ID).exists());
        log.remove_conversation(ID).unwrap();
    }

    #[test]
    fn pruning_drops_the_old_and_then_the_oldest_over_the_limit() {
        let dir = tempfile::tempdir().unwrap();
        let log = SentLog::new(dir.path());
        log.record(ID, 1, 1, &request("x")).unwrap();
        let now = homedeck_core::time::unix_timestamp_now();
        assert_eq!(log.prune(30, u64::MAX, now).unwrap(), 0);
        assert_eq!(log.prune(30, u64::MAX, now + 31 * 86_400).unwrap(), 1);
        assert!(log.entries(ID).unwrap().is_empty());
        log.record(ID, 1, 1, &request("x")).unwrap();
        log.record(ID, 1, 1, &request("y")).unwrap();
        assert_eq!(log.prune(30, 0, now).unwrap(), 2);
    }
}

//! One chat folder as an object: find it, read and save its state, write its parts.
//!
//! Every method is synchronous and file-only, so a caller may run it on a worker thread. The
//! caller holds the chat's lock for the whole call; the folder is resolved once per method,
//! so all files of one operation land in the same folder.

use std::path::{Path, PathBuf};

use crate::error::{ChatsError, Result};
use crate::fileio::{Fs, RealFs};
use crate::layout::{find_chat_folder, list_parts};
use crate::reader::iter_part_records;
use crate::record::{MessageRecord, Record};
use crate::recover::recover_chat_with;
use crate::state::{ChatState, load_state};
use crate::time::UtcSeconds;
use crate::writer::{ChunkWriter, Clock};

pub struct ChatStore<C, F = RealFs> {
    root: PathBuf,
    chat_id: i64,
    default_name: String,
    max_chunk_bytes: u64,
    clock: C,
    fs: F,
    folder: Option<PathBuf>,
}

impl<C: Clock> ChatStore<C, RealFs> {
    pub fn new(
        root: impl Into<PathBuf>,
        chat_id: i64,
        default_name: impl Into<String>,
        max_chunk_bytes: u64,
        clock: C,
    ) -> Self {
        Self::with_fs(root, chat_id, default_name, max_chunk_bytes, clock, RealFs)
    }
}

impl<C: Clock, F: Fs> ChatStore<C, F> {
    pub fn with_fs(
        root: impl Into<PathBuf>,
        chat_id: i64,
        default_name: impl Into<String>,
        max_chunk_bytes: u64,
        clock: C,
        fs: F,
    ) -> Self {
        Self {
            root: root.into(),
            chat_id,
            default_name: default_name.into(),
            max_chunk_bytes,
            clock,
            fs,
            folder: None,
        }
    }

    /// The folder found by the last [`resolve_folder`](Self::resolve_folder), else the default
    /// one; no disk access.
    pub fn folder(&self) -> PathBuf {
        self.folder
            .clone()
            .unwrap_or_else(|| self.root.join(&self.default_name))
    }

    /// The cached folder while it exists, else the folder whose state names this chat, else
    /// `<root>/<default_name>`, which the first write creates.
    pub fn resolve_folder(&mut self) -> Result<PathBuf> {
        if let Some(cached) = self.folder.as_ref().filter(|folder| folder.is_dir()) {
            return Ok(cached.clone());
        }
        let folder = match find_chat_folder(&self.root, self.chat_id)? {
            Some(found) => found,
            None => self.root.join(&self.default_name),
        };
        self.folder = Some(folder.clone());
        Ok(folder)
    }

    pub fn writer(&mut self) -> Result<ChunkWriter<&C, &F>> {
        let folder = self.resolve_folder()?;
        Ok(ChunkWriter::with_fs(
            folder,
            self.max_chunk_bytes,
            &self.clock,
            &self.fs,
        ))
    }

    pub fn load(&mut self) -> Result<Option<ChatState>> {
        load_state(&self.resolve_folder()?)
    }

    pub fn require(&mut self) -> Result<ChatState> {
        self.load()?.ok_or(ChatsError::StateGone {
            chat_id: self.chat_id,
        })
    }

    /// The chat's state: the saved one; or, for a folder that holds parts but no usable
    /// state, the recovered one; or a fresh one for a chat never seen.
    pub fn open_or_create(&mut self, title: &str, username: Option<&str>) -> Result<ChatState> {
        let folder = self.resolve_folder()?;
        if let Some(state) = load_state(&folder)? {
            return Ok(state);
        }
        if !list_parts(&folder)?.is_empty() {
            return self.recover(Some(title));
        }
        let state = ChatState::new(self.chat_id, title, username, self.clock.now());
        self.save(&state)
    }

    pub fn save(&mut self, state: &ChatState) -> Result<ChatState> {
        self.writer()?.update_state(state)
    }

    pub fn append(&mut self, state: &ChatState, records: &[Record]) -> Result<ChatState> {
        self.writer()?.append(state, records)
    }

    pub fn write_month(
        &mut self,
        state: &ChatState,
        month: &str,
        messages: &[MessageRecord],
    ) -> Result<ChatState> {
        self.writer()?.write_month(state, month, messages)
    }

    pub fn merge_month(
        &mut self,
        state: &ChatState,
        month: &str,
        messages: &[MessageRecord],
    ) -> Result<ChatState> {
        self.writer()?.merge_month(state, month, messages)
    }

    pub fn recover(&mut self, title: Option<&str>) -> Result<ChatState> {
        let folder = self.resolve_folder()?;
        recover_chat_with(
            &self.fs,
            &folder,
            self.clock.now(),
            Some(self.chat_id),
            title,
        )
    }

    /// The date of the first message of the oldest listed part; unreadable parts are skipped.
    pub fn oldest_message_date(&mut self, state: &ChatState) -> Result<Option<UtcSeconds>> {
        let folder = self.resolve_folder()?;
        Ok(oldest_message_date(&folder, state))
    }
}

fn oldest_message_date(folder: &Path, state: &ChatState) -> Option<UtcSeconds> {
    state.chunks.keys().find_map(|key| {
        let records = iter_part_records(&folder.join(format!("{key}.jsonl"))).ok()?;
        records
            .map_while(std::result::Result::ok)
            .find_map(|record| match record {
                Record::Message(message) => Some(message.date),
                _ => None,
            })
    })
}

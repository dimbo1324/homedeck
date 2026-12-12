//! The worker's view of its chat folder. Everything is synchronous file work; the `async`
//! methods hand the heavy kinds to the blocking pool. The caller holds the chat's lock.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use homedeck_chats::layout::{find_chat_folder, list_parts};
use homedeck_chats::recover::recover_chat;
use homedeck_chats::state::{ChatState, load_state};
use homedeck_chats::writer::{ChunkWriter, Clock};
use homedeck_chats::{ChatsError, MessageRecord, Record};

use crate::clock::SharedClock;
use crate::halt::HaltResult;
use crate::io::{IoMode, run_blocking};
use crate::worker::buffer::split_late;

type ChatsResult<T> = homedeck_chats::Result<T>;

#[derive(Clone)]
pub(crate) struct WorkerStore {
    root: PathBuf,
    chat_id: i64,
    default_name: String,
    max_chunk_bytes: u64,
    clock: SharedClock,
    io: IoMode,
    folder: Arc<Mutex<Option<PathBuf>>>,
}

impl WorkerStore {
    pub(crate) fn new(
        root: PathBuf,
        chat_id: i64,
        default_name: String,
        max_chunk_bytes: u64,
        clock: SharedClock,
        io: IoMode,
    ) -> Self {
        Self {
            root,
            chat_id,
            default_name,
            max_chunk_bytes,
            clock,
            io,
            folder: Arc::default(),
        }
    }

    pub(crate) fn resolve_folder(&self) -> ChatsResult<PathBuf> {
        let mut cached = self
            .folder
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(folder) = cached.as_ref().filter(|folder| folder.is_dir()) {
            return Ok(folder.clone());
        }
        let folder = find_chat_folder(&self.root, self.chat_id)?
            .unwrap_or_else(|| self.root.join(&self.default_name));
        *cached = Some(folder.clone());
        Ok(folder)
    }

    pub(crate) fn load(&self) -> ChatsResult<Option<ChatState>> {
        load_state(&self.resolve_folder()?)
    }

    pub(crate) fn require(&self) -> ChatsResult<ChatState> {
        self.load()?.ok_or(ChatsError::StateGone {
            chat_id: self.chat_id,
        })
    }

    pub(crate) fn save(&self, state: &ChatState) -> ChatsResult<ChatState> {
        self.writer()?.update_state(state)
    }

    fn writer(&self) -> ChatsResult<ChunkWriter<SharedClock>> {
        Ok(ChunkWriter::new(
            self.resolve_folder()?,
            self.max_chunk_bytes,
            self.clock.clone(),
        ))
    }

    fn has_parts_now(&self) -> ChatsResult<bool> {
        Ok(!list_parts(&self.resolve_folder()?)?.is_empty())
    }

    pub(crate) fn recover_now(&self, title: &str) -> ChatsResult<ChatState> {
        let folder = self.resolve_folder()?;
        recover_chat(&folder, self.clock.now(), Some(self.chat_id), Some(title))
    }

    pub(crate) async fn has_parts(&self) -> HaltResult<bool> {
        let store = self.clone();
        Ok(run_blocking(self.io, move || store.has_parts_now()).await??)
    }

    pub(crate) async fn recover(&self, title: &str) -> HaltResult<ChatState> {
        let (store, title) = (self.clone(), title.to_string());
        Ok(run_blocking(self.io, move || store.recover_now(&title)).await??)
    }

    pub(crate) async fn append(
        &self,
        state: &ChatState,
        records: Vec<Record>,
    ) -> HaltResult<ChatState> {
        let (store, state) = (self.clone(), state.clone());
        Ok(run_blocking(self.io, move || store.writer()?.append(&state, &records)).await??)
    }

    /// Returns `state` unchanged when every message is already stored.
    pub(crate) async fn merge_month(
        &self,
        state: &ChatState,
        month: &str,
        messages: Vec<MessageRecord>,
    ) -> HaltResult<ChatState> {
        let (store, state, month) = (self.clone(), state.clone(), month.to_string());
        Ok(run_blocking(self.io, move || {
            store.writer()?.merge_month(&state, &month, &messages)
        })
        .await??)
    }

    /// Appends new records and merges what is at or below `last_id` into its own month.
    pub(crate) async fn write_live(
        &self,
        state: &ChatState,
        records: Vec<Record>,
    ) -> HaltResult<ChatState> {
        let (append, mut late) = split_late(records, state.last_id);
        let mut state = state.clone();
        if !append.is_empty() {
            state = self.append(&state, append).await?;
        }
        late.sort_by_key(|message| (message.date.month_key(), message.msg_id));
        let mut start = 0;
        while start < late.len() {
            let month = late[start].date.month_key();
            let end = late[start..]
                .iter()
                .position(|message| message.date.month_key() != month)
                .map_or(late.len(), |offset| start + offset);
            state = self
                .merge_month(&state, &month, late[start..end].to_vec())
                .await?;
            start = end;
        }
        Ok(state)
    }
}

use std::io;
use std::path::{Path, PathBuf};

pub type Result<T, E = ChatsError> = std::result::Result<T, E>;

#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum ChatsError {
    #[error("cannot {action} {}: {source}", path.display())]
    Io {
        action: &'static str,
        path: PathBuf,
        #[source]
        source: io::Error,
    },

    /// `state.json` exists but cannot be read now (a lock, permissions, an I/O error).
    /// Unlike a missing or broken file it must not be rebuilt over: retry later.
    #[error("state.json of {} cannot be read now: {source}", folder.display())]
    StateUnreadable {
        folder: PathBuf,
        #[source]
        source: io::Error,
    },

    /// A part that `state.json` counts was deleted by hand; recovery has to take note of it
    /// before anything is appended.
    #[error("{part} is listed in state.json but missing from {}", folder.display())]
    PartMissing { folder: PathBuf, part: String },

    #[error("{month} needs more than {} parts", crate::layout::MAX_PART_NUMBER)]
    TooManyParts { month: String },

    #[error("cannot recover {}: no record names the chat and no chat id was given", folder.display())]
    NoChatId { folder: PathBuf },

    #[error("the state of chat {chat_id} is gone")]
    StateGone { chat_id: i64 },

    #[error("the archive {} is in use by another process", root.display())]
    Locked { root: PathBuf },
}

impl ChatsError {
    pub fn io(action: &'static str, path: &Path, source: io::Error) -> Self {
        Self::Io {
            action,
            path: path.to_path_buf(),
            source,
        }
    }
}

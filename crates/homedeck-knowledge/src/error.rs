use std::path::PathBuf;

use crate::packs::PacksError;
use crate::query::QueryError;
use crate::topics::TopicsError;
use crate::userdata::UserDataError;

pub type Result<T, E = KnowledgeError> = std::result::Result<T, E>;

/// No message carries the searched text or a message of a chat.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum KnowledgeError {
    #[error("the search index failed: {0}")]
    Database(#[from] rusqlite::Error),

    #[error(transparent)]
    Archive(#[from] homedeck_chats::ChatsError),

    #[error("cannot {action} {}: {source}", path.display())]
    Io {
        action: &'static str,
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    #[error("the search index is being updated by another homedeck")]
    Busy,

    #[error("this SQLite was built without the FTS5 trigram tokenizer, so there is no search")]
    NoTrigram,

    #[error("there is no search index yet; build it with `homedeck knowledge reindex`")]
    NoIndex,

    #[error(transparent)]
    Query(#[from] QueryError),

    #[error(transparent)]
    Topics(#[from] TopicsError),

    #[error(transparent)]
    UserData(#[from] UserDataError),

    #[error(transparent)]
    Packs(#[from] PacksError),
}

impl KnowledgeError {
    pub(crate) fn io(action: &'static str, path: &std::path::Path, source: std::io::Error) -> Self {
        Self::Io {
            action,
            path: path.to_path_buf(),
            source,
        }
    }
}

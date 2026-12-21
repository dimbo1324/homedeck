//! The indexer's one error type. Texts name what failed, never a message, a name or a path
//! inside a chat's media.

pub(crate) type Result<T, E = IndexError> = std::result::Result<T, E>;

#[derive(Debug, thiserror::Error)]
pub(crate) enum IndexError {
    #[error("database: {0}")]
    Database(#[from] sqlx::Error),
    #[error("database: {0}")]
    Repository(#[from] server_db::DbError),
    #[error("bus: {0}")]
    Bus(#[from] server_common::CommonError),
    #[error("archive: {0}")]
    Archive(#[from] homedeck_chats::ChatsError),
    #[error("storage: {0}")]
    Storage(#[from] server_common::storage::StorageError),
    #[error("file system: {0}")]
    Io(#[from] std::io::Error),
    #[error("a blocking task failed: {0}")]
    Task(#[from] tokio::task::JoinError),
}

use crate::failure::ApiFailure;

#[derive(Debug, thiserror::Error)]
pub(crate) enum BackupError {
    #[error("a backup is already running")]
    Busy,
    #[error("backup files: {0}")]
    Io(#[from] std::io::Error),
    #[error("zip: {0}")]
    Zip(#[from] zip::result::ZipError),
    #[error("database: {0}")]
    Db(#[from] sqlx::Error),
    #[error("pg_dump failed: {0}")]
    Dump(String),
    #[error("pg_restore failed: {0}")]
    Restore(String),
    #[error("not enough free space for the backup: it needs about {needed} bytes, {free} are free")]
    NoSpace { needed: u64, free: u64 },
    #[error("`{0}` alone does not fit in a volume; raise backup.max_volume_bytes")]
    PieceTooLarge(String),
    #[error("{0}")]
    Inconsistent(String),
    #[error("no such backup")]
    NotFound,
    #[error("a backup id looks like 2026-12-21T03-00-00Z")]
    BadId,
    #[error("the Docker proxy: {0}")]
    Docker(String),
    #[error("the backup was cancelled")]
    Cancelled,
    #[error("a backup task failed: {0}")]
    Task(String),
    #[error("the storage registry cannot be used: {0}")]
    Registry(#[from] server_common::storage::StorageError),
}

impl From<tokio::task::JoinError> for BackupError {
    fn from(error: tokio::task::JoinError) -> Self {
        Self::Task(error.to_string())
    }
}

impl From<BackupError> for ApiFailure {
    fn from(error: BackupError) -> Self {
        match error {
            BackupError::Busy => ApiFailure::conflict("a backup is already running"),
            BackupError::NotFound => ApiFailure::not_found("no such backup"),
            BackupError::BadId => ApiFailure::bad_request(error.to_string()),
            BackupError::NoSpace { .. } => ApiFailure::new(
                axum::http::StatusCode::INSUFFICIENT_STORAGE,
                "insufficient_storage",
                error.to_string(),
            ),
            other => ApiFailure::internal(other),
        }
    }
}

use axum::http::StatusCode;
use server_common::storage::StorageError;

use crate::confirm::TokenError;
use crate::failure::ApiFailure;

#[derive(Debug, thiserror::Error)]
pub(crate) enum StorageApiError {
    #[error("a storage switch is the owner's button: only the bot and hdctl may ask for it")]
    NotOwner,
    #[error("the storage registry cannot be used: {0}")]
    Registry(StorageError),
    #[error("part {0} is not in the registry")]
    UnknownPart(u32),
    #[error("part {0} is not attached, or its folder is not there")]
    Offline(u32),
    #[error("part {0} belongs to another installation")]
    ForeignPart(u32),
    #[error("part {0} holds messages of its own and cannot be rewritten for the archive")]
    InUse(u32),
    #[error("everything chosen is written to part {0} already")]
    AlreadyActive(u32),
    #[error("`{0}` is not one of archive, backups, exports")]
    BadKind(String),
    #[error("the confirmation is unknown or was used already")]
    UnknownToken,
    #[error("the confirmation expired; prepare the switch again")]
    ExpiredToken,
    #[error("the confirmation belongs to someone else")]
    ForeignToken,
    #[error("a switch, a backup, a restore check or a cleanup is running")]
    Busy,
    #[error("database: {0}")]
    Db(#[from] sqlx::Error),
    #[error("audit: {0}")]
    Audit(#[from] server_db::DbError),
    #[error("a storage task failed: {0}")]
    Task(String),
}

impl From<tokio::task::JoinError> for StorageApiError {
    fn from(error: tokio::task::JoinError) -> Self {
        Self::Task(error.to_string())
    }
}

impl From<StorageError> for StorageApiError {
    fn from(error: StorageError) -> Self {
        match error {
            StorageError::UnknownPart(number) => Self::UnknownPart(number),
            StorageError::NotAttached(number) => Self::Offline(number),
            StorageError::ForeignPart { number } => Self::ForeignPart(number),
            other => Self::Registry(other),
        }
    }
}

impl From<TokenError> for StorageApiError {
    fn from(error: TokenError) -> Self {
        match error {
            TokenError::Unknown => Self::UnknownToken,
            TokenError::Expired => Self::ExpiredToken,
            TokenError::Foreign => Self::ForeignToken,
        }
    }
}

impl From<StorageApiError> for ApiFailure {
    fn from(error: StorageApiError) -> Self {
        match error {
            StorageApiError::NotOwner | StorageApiError::ForeignToken => {
                ApiFailure::forbidden(error.to_string())
            }
            StorageApiError::UnknownPart(_) => ApiFailure::not_found(error.to_string()),
            StorageApiError::BadKind(_) => ApiFailure::bad_request(error.to_string()),
            StorageApiError::Offline(_)
            | StorageApiError::ForeignPart(_)
            | StorageApiError::InUse(_)
            | StorageApiError::AlreadyActive(_)
            | StorageApiError::UnknownToken
            | StorageApiError::ExpiredToken
            | StorageApiError::Busy => ApiFailure::conflict(error.to_string()),
            StorageApiError::Registry(_) => ApiFailure::new(
                StatusCode::SERVICE_UNAVAILABLE,
                "registry_unreadable",
                error.to_string(),
            ),
            other => ApiFailure::internal(other),
        }
    }
}

use axum::http::StatusCode;

use crate::failure::ApiFailure;

#[derive(Debug, thiserror::Error)]
pub(crate) enum CleanupError {
    #[error("a cleanup is the owner's button: only the bot and hdctl may ask for it")]
    NotOwner,
    #[error("no target was chosen")]
    NothingChosen,
    #[error("the confirmation is unknown or was used already")]
    UnknownToken,
    #[error("the confirmation expired; prepare the cleanup again")]
    ExpiredToken,
    #[error("the confirmation belongs to someone else")]
    ForeignToken,
    #[error("removing everything needs the typed phrase")]
    PhraseRequired,
    #[error("a cleanup, a backup or a restore check is running")]
    Busy,
    #[error("database: {0}")]
    Db(#[from] sqlx::Error),
    #[error("audit: {0}")]
    Audit(#[from] server_db::DbError),
    #[error("files: {0}")]
    Io(#[from] std::io::Error),
    #[error("a cleanup task failed: {0}")]
    Task(String),
    #[error("the storage registry cannot be used: {0}")]
    Registry(#[from] server_common::storage::StorageError),
}

impl From<tokio::task::JoinError> for CleanupError {
    fn from(error: tokio::task::JoinError) -> Self {
        Self::Task(error.to_string())
    }
}

impl From<CleanupError> for ApiFailure {
    fn from(error: CleanupError) -> Self {
        match error {
            CleanupError::NothingChosen => ApiFailure::bad_request(error.to_string()),
            CleanupError::NotOwner => ApiFailure::forbidden(error.to_string()),
            CleanupError::UnknownToken | CleanupError::ExpiredToken => {
                ApiFailure::conflict(error.to_string())
            }
            CleanupError::ForeignToken => ApiFailure::forbidden(error.to_string()),
            CleanupError::PhraseRequired => ApiFailure::new(
                StatusCode::CONFLICT,
                "confirmation_required",
                error.to_string(),
            ),
            CleanupError::Busy => ApiFailure::conflict(error.to_string()),
            other => ApiFailure::internal(other),
        }
    }
}

/// Why a step failed, as the fixed word the result carries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Reason {
    Io,
    Database,
    Bus,
    CollectorUnavailable,
    CollectorRefused,
    CollectorBusy,
    Timeout,
    Registry,
}

impl Reason {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Io => "io_error",
            Self::Database => "database_error",
            Self::Bus => "bus_error",
            Self::CollectorUnavailable => "collector_unavailable",
            Self::CollectorRefused => "collector_refused",
            Self::CollectorBusy => "collector_busy",
            Self::Timeout => "timeout",
            Self::Registry => "registry_unreadable",
        }
    }
}

impl From<&CleanupError> for Reason {
    fn from(error: &CleanupError) -> Self {
        match error {
            CleanupError::Db(_) => Self::Database,
            CleanupError::Registry(_) => Self::Registry,
            _ => Self::Io,
        }
    }
}

/// A step that did not finish: the fixed reason for the result, the detail for the log.
#[derive(Debug)]
pub(crate) struct StepFailure {
    pub(crate) reason: Reason,
    pub(crate) detail: String,
}

impl StepFailure {
    pub(crate) fn new(reason: Reason, detail: impl std::fmt::Display) -> Self {
        Self {
            reason,
            detail: detail.to_string(),
        }
    }
}

impl From<sqlx::Error> for StepFailure {
    fn from(error: sqlx::Error) -> Self {
        Self::new(Reason::Database, error)
    }
}

impl From<std::io::Error> for StepFailure {
    fn from(error: std::io::Error) -> Self {
        Self::new(Reason::Io, error.kind().to_string())
    }
}

impl From<CleanupError> for StepFailure {
    fn from(error: CleanupError) -> Self {
        Self::new(Reason::from(&error), error)
    }
}

impl From<tokio::task::JoinError> for StepFailure {
    fn from(error: tokio::task::JoinError) -> Self {
        Self::new(Reason::Io, error)
    }
}

impl std::fmt::Display for StepFailure {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.reason.as_str())
    }
}

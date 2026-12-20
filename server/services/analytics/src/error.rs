use server_common::bus::HandlerError;

use crate::sketch::SketchError;

pub type Result<T, E = AnalyticsError> = std::result::Result<T, E>;

#[derive(Debug, thiserror::Error)]
pub enum AnalyticsError {
    #[error("database: {0}")]
    Database(#[from] sqlx::Error),
    #[error("database: {0}")]
    Repository(#[from] server_db::DbError),
    #[error("sketch: {0}")]
    Sketch(#[from] SketchError),
    #[error("period: {0}")]
    Period(String),
    #[error("the service is stopping")]
    Stopping,
}

impl AnalyticsError {
    pub fn period(error: impl std::fmt::Display) -> Self {
        Self::Period(error.to_string())
    }

    /// A bad period will never become good; everything else (a database that is restarting,
    /// a shutdown in the middle of a job) may succeed on a later delivery.
    pub fn into_handler(self) -> HandlerError {
        match self {
            Self::Period(reason) => HandlerError::fatal(reason),
            other => HandlerError::retry(other),
        }
    }
}

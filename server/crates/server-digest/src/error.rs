use server_common::CommonError;

#[derive(Debug, thiserror::Error)]
pub enum DigestError {
    #[error("database: {0}")]
    Database(#[from] sqlx::Error),
    #[error("database: {0}")]
    Repository(#[from] server_db::DbError),
    #[error("model gateway: {0}")]
    Llm(String),
    #[error("bus: {0}")]
    Bus(String),
    #[error("privacy check: {0}")]
    Privacy(String),
    #[error("digest {0} does not exist")]
    NotFound(i64),
    #[error("invalid request: {0}")]
    Invalid(String),
    #[error("there is nothing to report in this period")]
    NothingToReport,
    #[error("the stored digest is unreadable: {0}")]
    Corrupt(String),
}

impl DigestError {
    /// Whether the same job may succeed when tried again later.
    pub fn is_transient(&self) -> bool {
        matches!(
            self,
            Self::Database(_)
                | Self::Repository(_)
                | Self::Llm(_)
                | Self::Bus(_)
                | Self::Privacy(_)
        )
    }
}

impl From<CommonError> for DigestError {
    fn from(error: CommonError) -> Self {
        match error {
            CommonError::Llm(reason) => Self::Llm(reason),
            CommonError::Privacy(reason) => Self::Privacy(reason),
            CommonError::Bus(reason) => Self::Bus(reason),
            CommonError::Request { .. } => Self::Bus(error.to_string()),
            CommonError::Codec(error) => Self::Corrupt(error.to_string()),
            other => Self::Invalid(other.to_string()),
        }
    }
}

pub(crate) type Result<T, E = DigestError> = std::result::Result<T, E>;

#[cfg(test)]
mod tests;

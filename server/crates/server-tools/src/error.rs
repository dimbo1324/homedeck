//! What a tool call can fail with. A message never carries a chat's text, a name or a secret:
//! it says what was wrong with the call, in words the model (or the owner) can act on.

pub type Result<T, E = ToolError> = std::result::Result<T, E>;

#[derive(Debug, thiserror::Error)]
pub enum ToolError {
    #[error("invalid arguments: {0}")]
    InvalidArgs(String),

    #[error("not found: {0}")]
    NotFound(String),

    /// A dependency the call needs does not answer: the enricher, the model gateway.
    #[error("{0}")]
    Unavailable(String),

    #[error("{0}")]
    Privacy(String),

    #[error("database error")]
    Db(#[from] sqlx::Error),

    #[error("{0}")]
    Internal(String),
}

impl ToolError {
    pub fn invalid(message: impl Into<String>) -> Self {
        Self::InvalidArgs(message.into())
    }

    pub fn not_found(message: impl Into<String>) -> Self {
        Self::NotFound(message.into())
    }

    pub fn unavailable(message: impl Into<String>) -> Self {
        Self::Unavailable(message.into())
    }

    /// The code of `server_common::api::ApiError` this failure maps to.
    pub fn code(&self) -> &'static str {
        match self {
            Self::InvalidArgs(_) => "bad_request",
            Self::NotFound(_) => "not_found",
            Self::Unavailable(_) => "upstream",
            Self::Privacy(_) | Self::Db(_) | Self::Internal(_) => "internal",
        }
    }
}

impl From<server_db::DbError> for ToolError {
    fn from(error: server_db::DbError) -> Self {
        match error {
            server_db::DbError::Sqlx(error) => Self::Db(error),
            server_db::DbError::NotFound(what) => Self::NotFound(what),
            server_db::DbError::Invalid(what) => Self::InvalidArgs(what),
            other => Self::Internal(other.to_string()),
        }
    }
}

impl From<server_common::CommonError> for ToolError {
    fn from(error: server_common::CommonError) -> Self {
        use server_common::CommonError;
        match error {
            CommonError::Privacy(reason) => Self::Privacy(reason),
            CommonError::Llm(_)
            | CommonError::Spending(_)
            | CommonError::Bus(_)
            | CommonError::Request { .. } => Self::Unavailable(error.to_string()),
            other => Self::Internal(other.to_string()),
        }
    }
}

impl From<serde_json::Error> for ToolError {
    fn from(error: serde_json::Error) -> Self {
        Self::Internal(error.to_string())
    }
}

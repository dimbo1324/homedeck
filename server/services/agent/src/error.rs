use axum::Json;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use server_common::api::ApiError;
use server_tools::ToolError;

#[derive(Debug, thiserror::Error)]
pub(crate) enum AgentError {
    #[error("{0}")]
    BadRequest(String),
    #[error("{0}")]
    NotFound(String),
    #[error("{0}")]
    Upstream(String),
    #[error("the answer took longer than {0} s")]
    Timeout(u64),
    #[error("the service is shutting down")]
    ShuttingDown,
    #[error("{0}")]
    Internal(String),
}

impl AgentError {
    pub(crate) fn status(&self) -> StatusCode {
        match self {
            Self::BadRequest(_) => StatusCode::BAD_REQUEST,
            Self::NotFound(_) => StatusCode::NOT_FOUND,
            Self::Upstream(_) | Self::ShuttingDown => StatusCode::SERVICE_UNAVAILABLE,
            Self::Timeout(_) => StatusCode::GATEWAY_TIMEOUT,
            Self::Internal(_) => StatusCode::INTERNAL_SERVER_ERROR,
        }
    }

    pub(crate) fn code(&self) -> &'static str {
        match self {
            Self::BadRequest(_) => "bad_request",
            Self::NotFound(_) => "not_found",
            Self::Upstream(_) | Self::Timeout(_) | Self::ShuttingDown => "upstream",
            Self::Internal(_) => "internal",
        }
    }

    pub(crate) fn reason(&self) -> &'static str {
        match self {
            Self::Timeout(_) => "timeout",
            Self::ShuttingDown => "shutting_down",
            other => other.code(),
        }
    }
}

impl From<ToolError> for AgentError {
    fn from(error: ToolError) -> Self {
        match error {
            ToolError::InvalidArgs(_) => Self::BadRequest(error.to_string()),
            ToolError::NotFound(_) => Self::NotFound(error.to_string()),
            ToolError::Unavailable(_) => Self::Upstream(error.to_string()),
            ToolError::Db(ref source) => {
                tracing::error!(error = %source, "database error in a tool");
                Self::Internal("database error".to_string())
            }
            ToolError::Privacy(_) | ToolError::Internal(_) => Self::Internal(error.to_string()),
        }
    }
}

impl From<sqlx::Error> for AgentError {
    fn from(error: sqlx::Error) -> Self {
        tracing::error!(%error, "database error");
        Self::Internal("database error".to_string())
    }
}

impl From<server_common::CommonError> for AgentError {
    fn from(error: server_common::CommonError) -> Self {
        use server_common::CommonError;
        match error {
            CommonError::Llm(_)
            | CommonError::Spending(_)
            | CommonError::Bus(_)
            | CommonError::Request { .. } => Self::Upstream(error.to_string()),
            other => Self::Internal(other.to_string()),
        }
    }
}

impl From<server_db::DbError> for AgentError {
    fn from(error: server_db::DbError) -> Self {
        tracing::error!(%error, "database error");
        Self::Internal("database error".to_string())
    }
}

impl IntoResponse for AgentError {
    fn into_response(self) -> Response {
        let body = ApiError {
            code: self.code().to_string(),
            message: self.to_string(),
        };
        (self.status(), Json(body)).into_response()
    }
}

#[cfg(test)]
mod tests;

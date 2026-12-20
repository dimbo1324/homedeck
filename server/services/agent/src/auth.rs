//! Bearer tokens (spec §5.6): `internal_token` for the bot and `hdctl`, `mcp_token` for MCP
//! clients. Compared without an early exit, so the time taken says nothing about how many
//! leading characters were right.

use std::sync::Arc;

use axum::Json;
use axum::extract::{Request, State};
use axum::http::{StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use server_common::SecretString;
use server_common::api::ApiError;

#[derive(Clone)]
pub(crate) struct Bearer {
    token: Arc<SecretString>,
}

impl Bearer {
    pub(crate) fn new(token: SecretString) -> Self {
        Self {
            token: Arc::new(token),
        }
    }

    fn accepts(&self, presented: &str) -> bool {
        let expected = self.token.expose().as_bytes();
        if expected.is_empty() {
            return false;
        }
        let presented = presented.as_bytes();
        let mut difference = expected.len() ^ presented.len();
        for (index, byte) in expected.iter().enumerate() {
            difference |= usize::from(byte ^ presented.get(index).copied().unwrap_or(0));
        }
        difference == 0
    }
}

pub(crate) async fn require(
    State(bearer): State<Bearer>,
    request: Request,
    next: Next,
) -> Response {
    let presented = request
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "))
        .map(str::trim);
    match presented {
        Some(token) if bearer.accepts(token) => next.run(request).await,
        _ => {
            let body = ApiError {
                code: "unauthorized".to_string(),
                message: "a valid bearer token is required".to_string(),
            };
            (StatusCode::UNAUTHORIZED, Json(body)).into_response()
        }
    }
}

#[cfg(test)]
mod tests;

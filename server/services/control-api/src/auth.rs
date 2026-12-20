//! Authentication and the audit trail, applied to every `/v1` route.
//!
//! The bearer token is compared in constant time. Every mutating call is recorded in
//! `audit_log` with the route pattern (never the concrete path: a chat key may be an
//! invitation link) and a sanitised, redacted copy of the body.

use axum::body::{Body, to_bytes};
use axum::extract::{MatchedPath, Request, State};
use axum::http::header::AUTHORIZATION;
use axum::http::{HeaderMap, Method};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use serde_json::{Value, json};
use server_common::api::{HEADER_ACTOR, HEADER_CHANNEL};
use sha2::{Digest, Sha256};

use crate::failure::ApiFailure;
use crate::input::sanitize_for_audit;
use crate::state::AppState;

const MAX_BODY_BYTES: usize = 1 << 20;
const MAX_ACTOR_CHARS: usize = 64;
const CHANNELS: [&str; 5] = ["bot", "cli", "mcp", "scheduler", "api"];

#[derive(Debug, Clone)]
pub(crate) struct Caller {
    pub(crate) actor: String,
    pub(crate) channel: String,
}

impl Caller {
    pub(crate) fn is_cli(&self) -> bool {
        self.channel == "cli"
    }
}

pub(crate) async fn authenticate(
    State(state): State<AppState>,
    mut request: Request,
    next: Next,
) -> Response {
    let caller = match identify(&state, request.headers()) {
        Ok(caller) => caller,
        Err(failure) => return failure.into_response(),
    };
    request.extensions_mut().insert(caller.clone());
    if matches!(
        *request.method(),
        Method::GET | Method::HEAD | Method::OPTIONS
    ) {
        return next.run(request).await;
    }
    audited(state, caller, request, next).await
}

fn identify(state: &AppState, headers: &HeaderMap) -> Result<Caller, ApiFailure> {
    check_headers(state.token.expose(), headers)
}

fn check_headers(expected_token: &str, headers: &HeaderMap) -> Result<Caller, ApiFailure> {
    let given = headers
        .get(AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(bearer)
        .ok_or_else(|| ApiFailure::unauthorized("a bearer token is required"))?;
    if expected_token.is_empty() || !tokens_match(expected_token, given) {
        return Err(ApiFailure::unauthorized("the token is not accepted"));
    }
    let actor = headers
        .get(HEADER_ACTOR)
        .and_then(|value| value.to_str().ok())
        .map(str::trim)
        .filter(|actor| valid_actor(actor))
        .ok_or_else(|| ApiFailure::forbidden("the X-Actor header is missing or not valid"))?;
    let channel = headers
        .get(HEADER_CHANNEL)
        .and_then(|value| value.to_str().ok())
        .map(|value| value.trim().to_ascii_lowercase())
        .filter(|value| CHANNELS.contains(&value.as_str()))
        .unwrap_or_else(|| "api".to_string());
    Ok(Caller {
        actor: actor.to_string(),
        channel,
    })
}

fn bearer(header: &str) -> Option<&str> {
    let (scheme, token) = header.split_once(' ')?;
    scheme
        .eq_ignore_ascii_case("bearer")
        .then_some(token.trim())
}

fn valid_actor(actor: &str) -> bool {
    !actor.is_empty()
        && actor.chars().count() <= MAX_ACTOR_CHARS
        && actor
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, ':' | '_' | '-' | '.'))
}

/// Compares digests, so neither the length nor the first differing byte shows in the time.
fn tokens_match(expected: &str, given: &str) -> bool {
    let expected = Sha256::digest(expected.as_bytes());
    let given = Sha256::digest(given.as_bytes());
    expected
        .iter()
        .zip(given.iter())
        .fold(0u8, |difference, (a, b)| difference | (a ^ b))
        == 0
}

#[cfg(test)]
mod tests;

async fn audited(state: AppState, caller: Caller, request: Request, next: Next) -> Response {
    let route = request
        .extensions()
        .get::<MatchedPath>()
        .map_or_else(|| "unmatched".to_string(), |path| path.as_str().to_string());
    let action = format!("{} {route}", request.method());
    let (parts, body) = request.into_parts();
    let bytes = match to_bytes(body, MAX_BODY_BYTES).await {
        Ok(bytes) => bytes,
        Err(_) => return ApiFailure::too_large().into_response(),
    };
    let body_copy = serde_json::from_slice::<Value>(&bytes).unwrap_or(Value::Null);
    let request = Request::from_parts(parts, Body::from(bytes));

    let response = next.run(request).await;

    if route != "/v1/audit" {
        let status = response.status();
        let result = if status.is_success() {
            "ok".to_string()
        } else {
            format!("http {}", status.as_u16())
        };
        let params = json!({ "body": sanitize_for_audit(body_copy) });
        if let Err(error) = server_db::audit::record(
            &state.pool,
            &caller.actor,
            &caller.channel,
            &action,
            params,
            &result,
        )
        .await
        {
            tracing::error!(%error, %action, "could not write the audit record");
        }
    }
    response
}

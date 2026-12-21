//! `POST /v1/ask`, `POST /v1/answers/{id}/rating`, `GET /v1/tools`, `POST /v1/tools/{name}`
//! (contracts: `server_common::api`).

use std::sync::{Arc, Mutex};
use std::time::Instant;

use axum::extract::{Path, State};
use axum::http::HeaderMap;
use axum::middleware::from_fn_with_state;
use axum::routing::{get, post};
use axum::{Json, Router};
use server_common::api::{
    AskRequest, AskResponse, HEADER_ACTOR, HEADER_CHANNEL, RateRequest, RateResponse,
    ToolCallRequest, ToolCallResponse,
};
use server_tools::privacy::Aliases;
use server_tools::{ToolContext, ToolEnv, ToolRegistry, ToolSpec};

use crate::agent::Agent;
use crate::auth::{Bearer, require};
use crate::error::AgentError;

const MAX_BODY_BYTES: usize = 256 * 1024;
const MAX_ACTOR_CHARS: usize = 64;

#[derive(Clone)]
pub(crate) struct ApiState {
    pub agent: Agent,
    pub env: Arc<ToolEnv>,
    pub registry: Arc<ToolRegistry>,
    /// Aliases for callers that have no conversation: one table for the process, so that `u3`
    /// means the same sender in every call.
    pub aliases: Arc<Mutex<Aliases>>,
}

pub(crate) fn router(state: ApiState, bearer: Bearer) -> Router {
    Router::new()
        .route("/v1/ask", post(ask))
        .route("/v1/answers/{id}/rating", post(rate))
        .route("/v1/tools", get(list_tools))
        .route("/v1/tools/{name}", post(call_tool))
        .route_layer(tower_http::limit::RequestBodyLimitLayer::new(
            MAX_BODY_BYTES,
        ))
        .route_layer(from_fn_with_state(bearer, require))
        .with_state(state)
}

fn header_value(headers: &HeaderMap, name: &str, default: &str) -> String {
    headers
        .get(name)
        .and_then(|value| value.to_str().ok())
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(|value| {
            value
                .chars()
                .filter(|c| c.is_ascii_graphic())
                .take(MAX_ACTOR_CHARS)
                .collect::<String>()
        })
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| default.to_string())
}

async fn ask(
    State(state): State<ApiState>,
    headers: HeaderMap,
    Json(request): Json<AskRequest>,
) -> Result<Json<AskResponse>, AgentError> {
    let actor = header_value(&headers, HEADER_ACTOR, "api");
    state.agent.ask(&actor, request).await.map(Json)
}

async fn rate(
    State(state): State<ApiState>,
    Path(id): Path<i64>,
    Json(request): Json<RateRequest>,
) -> Result<Json<RateResponse>, AgentError> {
    state.agent.rate(id, request.rating).await.map(Json)
}

async fn list_tools(State(state): State<ApiState>) -> Json<Vec<ToolSpec>> {
    Json(state.registry.specs())
}

async fn call_tool(
    State(state): State<ApiState>,
    Path(name): Path<String>,
    headers: HeaderMap,
    Json(request): Json<ToolCallRequest>,
) -> Result<Json<ToolCallResponse>, AgentError> {
    let started = Instant::now();
    let ctx = ToolContext::new(
        state.env.clone(),
        header_value(&headers, HEADER_ACTOR, "api"),
        header_value(&headers, HEADER_CHANNEL, "api"),
        state.aliases.clone(),
    );
    let outcome = state.registry.call(&ctx, &name, request.args).await?;
    Ok(Json(ToolCallResponse {
        tool: name,
        result: outcome.value,
        truncated: outcome.truncated,
        took_ms: u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
    }))
}

#[cfg(test)]
mod tests;

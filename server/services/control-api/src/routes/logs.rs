use axum::Json;
use axum::body::Bytes;
use axum::extract::{Path, State};
use serde::Deserialize;
use server_common::api::{Accepted, LogLines};

use crate::docker;
use crate::failure::ApiResult;
use crate::input::{ApiQuery, ConfirmQuery, body_confirm, require_confirm};
use crate::state::AppState;

#[derive(Debug, Deserialize)]
pub(crate) struct LogQuery {
    n: Option<usize>,
}

pub(crate) async fn get_logs(
    State(state): State<AppState>,
    Path(service): Path<String>,
    ApiQuery(query): ApiQuery<LogQuery>,
) -> ApiResult<LogLines> {
    let tail = query.n.unwrap_or(50).clamp(1, docker::MAX_TAIL);
    let lines = docker::logs(&state, &service, tail).await?;
    Ok(Json(LogLines { service, lines }))
}

pub(crate) async fn restart_service(
    State(state): State<AppState>,
    Path(service): Path<String>,
    ApiQuery(query): ApiQuery<ConfirmQuery>,
    body: Bytes,
) -> ApiResult<Accepted> {
    require_confirm(query.confirm || body_confirm(&body), "restarting a service")?;
    docker::restart(&state, &service).await?;
    tracing::info!(%service, "service restarted");
    Ok(Json(Accepted {
        accepted: true,
        detail: Some("restart requested".to_string()),
        job_id: None,
    }))
}

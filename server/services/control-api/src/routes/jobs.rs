use axum::extract::{Path, State};
use axum::{Extension, Json};
use jiff::Timestamp;
use server_common::api::{
    Accepted, BackupCheckRequest, BackupCheckResult, BackupList, BackupResult, JobView,
    ReindexRequest,
};
use server_common::events::{Envelope, ReindexJob};
use server_common::ids::new_event_id;
use server_common::subjects;

use crate::auth::Caller;
use crate::backup;
use crate::chat_key;
use crate::failure::{ApiFailure, ApiResult};
use crate::input::ApiJson;
use crate::jobs;
use crate::schedules;
use crate::state::AppState;

pub(crate) async fn list(State(state): State<AppState>) -> ApiResult<Vec<JobView>> {
    let rows = schedules::all(&state.pool).await?;
    Ok(Json(
        rows.iter().map(schedules::ScheduleRow::view).collect(),
    ))
}

pub(crate) async fn run(
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
    Path(name): Path<String>,
) -> ApiResult<Accepted> {
    let row = schedules::get(&state.pool, &name)
        .await?
        .ok_or_else(|| ApiFailure::not_found("no such job"))?;
    let event_id = new_event_id();
    jobs::spawn(&state, row, event_id.clone(), caller.actor);
    Ok(Json(Accepted {
        accepted: true,
        detail: Some("started".to_string()),
        job_id: Some(event_id),
    }))
}

fn parse_from(text: &str, state: &AppState) -> Result<Timestamp, ApiFailure> {
    let text = text.trim();
    if let Ok(at) = text.parse::<Timestamp>() {
        return Ok(at);
    }
    text.parse::<jiff::civil::Date>()
        .ok()
        .and_then(|date| date.to_zoned(state.zone.clone()).ok())
        .map(|zoned| zoned.timestamp())
        .ok_or_else(|| {
            ApiFailure::bad_request("`from` is a date (2026-12-01) or an RFC 3339 instant")
        })
}

pub(crate) async fn reindex(
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
    ApiJson(body): ApiJson<ReindexRequest>,
) -> ApiResult<Accepted> {
    let chat_id = match &body.chat {
        Some(key) => Some(chat_key::resolve(&state, key).await?.require_chat_id()?),
        None => None,
    };
    let from = body
        .from
        .as_deref()
        .map(|text| parse_from(text, &state))
        .transpose()?;
    let job = ReindexJob {
        chat_id,
        from,
        requested_by: caller.actor,
    };
    let envelope = Envelope::new(subjects::JOB_REINDEX, state.bus.source(), job);
    state.bus.publish(subjects::JOB_REINDEX, &envelope).await?;
    Ok(Json(Accepted {
        accepted: true,
        detail: None,
        job_id: Some(envelope.id),
    }))
}

pub(crate) async fn backup_now(State(state): State<AppState>) -> ApiResult<BackupResult> {
    Ok(Json(backup::run(&state).await?))
}

pub(crate) async fn backup_list(State(state): State<AppState>) -> ApiResult<BackupList> {
    Ok(Json(backup::list(&state).await?))
}

pub(crate) async fn backup_check(
    State(state): State<AppState>,
    ApiJson(body): ApiJson<BackupCheckRequest>,
) -> ApiResult<BackupCheckResult> {
    Ok(Json(backup::check::run(&state, body.id).await?))
}

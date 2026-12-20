use axum::extract::{Path, State};
use axum::{Extension, Json};
use jiff::Timestamp;
use knowledge_core::period::resolve_shorthand;
use serde::Deserialize;
use serde_json::Value;
use server_common::api::{
    Accepted, BuildDigest, DigestFeedback, DigestModeView, DigestPublished, DigestRendering,
    DigestView, EditDigest, RewriteDigest,
};
use server_common::config::DigestMode;
use server_common::digest_render;
use server_common::events::{
    DigestBuildJob, DigestEvent, DigestRewriteJob, DigestStatus, Envelope,
};
use server_common::subjects;
use server_db::settings::{self, keys};

use super::export::write_copy_logged;
use super::markdown::{self, apply_edit, header_of, mark_removed};
use super::store::{self, DigestRow};
use crate::auth::Caller;
use crate::chat_key;
use crate::effective;
use crate::failure::{ApiFailure, ApiResult};
use crate::input::{ApiJson, ApiQuery, ConfirmQuery, clean_name, require_confirm};
use crate::state::AppState;

const STATUSES: [&str; 6] = [
    "building",
    "draft",
    "approved",
    "published",
    "rejected",
    "failed",
];
const MAX_LIST: i64 = 100;

#[derive(Debug, Deserialize)]
pub(crate) struct ListQuery {
    status: Option<String>,
    limit: Option<i64>,
}

pub(crate) async fn list(
    State(state): State<AppState>,
    ApiQuery(query): ApiQuery<ListQuery>,
) -> ApiResult<Vec<DigestView>> {
    if let Some(status) = &query.status
        && !STATUSES.contains(&status.as_str())
    {
        return Err(ApiFailure::bad_request("unknown digest status"));
    }
    let limit = query.limit.unwrap_or(20).clamp(1, MAX_LIST);
    let rows = store::list(&state.pool, query.status.as_deref(), limit).await?;
    let views = rows
        .iter()
        .map(DigestRow::view)
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Json(views))
}

async fn load(state: &AppState, id: i64) -> Result<DigestRow, ApiFailure> {
    store::get(&state.pool, id)
        .await?
        .ok_or_else(|| ApiFailure::not_found("no such digest"))
}

async fn transition_failure(state: &AppState, id: i64, wanted: &str) -> ApiFailure {
    match store::get(&state.pool, id).await {
        Ok(Some(row)) => ApiFailure::conflict(format!(
            "the digest is {}; it cannot be {wanted}",
            row.status
        )),
        Ok(None) => ApiFailure::not_found("no such digest"),
        Err(error) => error.into(),
    }
}

pub(crate) async fn get(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> ApiResult<DigestView> {
    Ok(Json(load(&state, id).await?.view()?))
}

pub(crate) async fn rendering(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> ApiResult<DigestRendering> {
    let row = load(&state, id).await?;
    let (from, to) = row.period();
    let header = header_of(row.content_md.as_deref(), from, to, &state.zone);
    let items = row.items();
    let parts_html =
        digest_render::telegram_html_parts(&header.title, &header.period_label, &items);
    let long = digest_render::needs_telegraph(&parts_html);
    Ok(Json(DigestRendering {
        telegraph_title: long.then(|| header.title.clone()),
        telegraph_nodes: long.then(|| digest_render::telegraph_nodes(&header.period_label, &items)),
        parts_html,
    }))
}

pub(crate) async fn build(
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
    ApiJson(body): ApiJson<BuildDigest>,
) -> ApiResult<Accepted> {
    let now = Timestamp::now();
    let words = body.period.as_deref().unwrap_or("week");
    let period = resolve_shorthand(words, now, &state.zone)
        .ok_or_else(|| ApiFailure::bad_request("the period could not be understood"))?;
    let target = match clean_name(body.target)? {
        Some(target) => target,
        None => effective::load(&state).await?.default_target,
    };
    if target.trim().is_empty() {
        return Err(ApiFailure::bad_request(
            "no target: give one or set digest.default_target",
        ));
    }
    let chat_ids = chat_key::resolve_many(&state, &body.chats).await?;
    let job = DigestBuildJob {
        period_from: period.from,
        period_to: period.to,
        target,
        chat_tags: crate::input::clean_tags(body.chat_tags)?,
        chat_ids,
        style: clean_name(body.style)?,
        requested_by: caller.actor,
        schedule: None,
    };
    let envelope = Envelope::new(subjects::JOB_DIGEST_BUILD, state.bus.source(), job);
    state
        .bus
        .publish(subjects::JOB_DIGEST_BUILD, &envelope)
        .await?;
    Ok(Json(Accepted {
        accepted: true,
        detail: Some(period.label),
        job_id: Some(envelope.id),
    }))
}

async fn emit(
    state: &AppState,
    subject: &'static str,
    row: &DigestRow,
    status: DigestStatus,
    publish_at: Option<Timestamp>,
) -> Result<(), ApiFailure> {
    let (period_from, period_to) = row.period();
    let event = DigestEvent {
        digest_id: row.id,
        status,
        target: row.target_chat.clone(),
        period_from,
        period_to,
        publish_at,
    };
    let id = format!("digest:{}:{}", row.id, status.as_str());
    let envelope = Envelope::with_id(id, subject, state.bus.source(), event);
    state.bus.publish(subject, &envelope).await?;
    Ok(())
}

pub(super) async fn emit_approved(state: &AppState, row: &DigestRow) -> Result<(), ApiFailure> {
    emit(
        state,
        subjects::DIGEST_APPROVED,
        row,
        DigestStatus::Approved,
        Some(Timestamp::now()),
    )
    .await
}

pub(crate) async fn approve_digest(
    state: &AppState,
    id: i64,
    actor: &str,
    publish_now: bool,
) -> ApiResult<DigestView> {
    let Some(row) = store::approve(&state.pool, id, actor, publish_now).await? else {
        return Err(transition_failure(state, id, "approved").await);
    };
    let publish_at = publish_now.then(Timestamp::now);
    emit(
        state,
        subjects::DIGEST_APPROVED,
        &row,
        DigestStatus::Approved,
        publish_at,
    )
    .await?;
    Ok(Json(row.view()?))
}

pub(crate) async fn approve(
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
    Path(id): Path<i64>,
) -> ApiResult<DigestView> {
    approve_digest(&state, id, &caller.actor, false).await
}

pub(crate) async fn publish(
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
    Path(id): Path<i64>,
) -> ApiResult<DigestView> {
    approve_digest(&state, id, &caller.actor, true).await
}

pub(crate) async fn reject(
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
    Path(id): Path<i64>,
) -> ApiResult<DigestView> {
    let Some(row) = store::reject(&state.pool, id, &caller.actor).await? else {
        return Err(transition_failure(&state, id, "rejected").await);
    };
    write_copy_logged(&state, row.id, row.content_md.as_deref(), "_rejected").await;
    emit(
        &state,
        subjects::DIGEST_REJECTED,
        &row,
        DigestStatus::Rejected,
        None,
    )
    .await?;
    Ok(Json(row.view()?))
}

pub(crate) async fn rewrite(
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
    Path(id): Path<i64>,
    ApiJson(body): ApiJson<RewriteDigest>,
) -> ApiResult<Accepted> {
    let row = load(&state, id).await?;
    if row.status() != Some(DigestStatus::Draft) {
        return Err(ApiFailure::conflict("only a draft can be rewritten"));
    }
    if let Some(no) = body.item_no
        && !row.items().iter().any(|item| item.no == no)
    {
        return Err(ApiFailure::not_found("no such item"));
    }
    let job = DigestRewriteJob {
        digest_id: id,
        item_no: body.item_no,
        instructions: clean_name(body.instructions.map(|text| crate::input::clip(&text, 500)))?,
        requested_by: caller.actor,
    };
    let envelope = Envelope::new(subjects::JOB_DIGEST_REWRITE, state.bus.source(), job);
    state
        .bus
        .publish(subjects::JOB_DIGEST_REWRITE, &envelope)
        .await?;
    Ok(Json(Accepted {
        accepted: true,
        detail: None,
        job_id: Some(envelope.id),
    }))
}

pub(crate) async fn remove_item(
    State(state): State<AppState>,
    Path((id, no)): Path<(i64, u32)>,
) -> ApiResult<DigestView> {
    let row = load(&state, id).await?;
    if row.status() != Some(DigestStatus::Draft) {
        return Err(ApiFailure::conflict(
            "items can only be removed from a draft",
        ));
    }
    let mut items = row.items.clone();
    if !mark_removed(&mut items, no) {
        return Err(ApiFailure::not_found("no such item"));
    }
    store_items(&state, row, items).await
}

pub(crate) async fn edit_content(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    ApiJson(body): ApiJson<EditDigest>,
) -> ApiResult<DigestView> {
    let row = load(&state, id).await?;
    if row.status() != Some(DigestStatus::Draft) {
        return Err(ApiFailure::conflict("only a draft can be edited"));
    }
    let items = apply_edit(&row.items, &body.content_md).map_err(ApiFailure::bad_request)?;
    let (from, to) = row.period();
    let header = header_of(Some(&body.content_md), from, to, &state.zone);
    let mut edited = row.clone();
    edited.items = items.clone();
    let content = markdown::render(&header, &edited.items());
    persist(&state, id, &items, &content).await
}

/// Re-renders the stored text from `items` (keeping the header) and saves both.
async fn store_items(state: &AppState, row: DigestRow, items: Value) -> ApiResult<DigestView> {
    let (from, to) = row.period();
    let header = header_of(row.content_md.as_deref(), from, to, &state.zone);
    let mut changed = row.clone();
    changed.items = items.clone();
    let content = markdown::render(&header, &changed.items());
    persist(state, row.id, &items, &content).await
}

async fn persist(state: &AppState, id: i64, items: &Value, content: &str) -> ApiResult<DigestView> {
    match store::replace_content(&state.pool, id, items, content).await? {
        Some(saved) => Ok(Json(saved.view()?)),
        None => Err(transition_failure(state, id, "changed").await),
    }
}

pub(crate) async fn feedback(
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
    Path(id): Path<i64>,
    ApiJson(body): ApiJson<DigestFeedback>,
) -> ApiResult<Accepted> {
    if !matches!(body.verdict.as_str(), "up" | "down") {
        return Err(ApiFailure::bad_request("the verdict is `up` or `down`"));
    }
    let row = load(&state, id).await?;
    if !row.items().iter().any(|item| item.no == body.item_no) {
        return Err(ApiFailure::not_found("no such item"));
    }
    let item_no = i32::try_from(body.item_no)
        .map_err(|_| ApiFailure::bad_request("the item number is too large"))?;
    store::upsert_feedback(&state.pool, id, item_no, &body.verdict, &caller.actor).await?;
    Ok(Json(Accepted {
        accepted: true,
        detail: None,
        job_id: None,
    }))
}

pub(crate) async fn published(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    ApiJson(body): ApiJson<DigestPublished>,
) -> ApiResult<DigestView> {
    if body.message_ids.is_empty() {
        return Err(ApiFailure::bad_request(
            "a published digest has at least one message",
        ));
    }
    if body
        .telegraph_url
        .as_deref()
        .is_some_and(|url| !url.starts_with("https://"))
    {
        return Err(ApiFailure::bad_request(
            "the Telegraph address must be an https URL",
        ));
    }
    let Some(row) = store::mark_published(
        &state.pool,
        id,
        &body.message_ids,
        body.telegraph_url.as_deref(),
    )
    .await?
    else {
        return Err(transition_failure(&state, id, "marked published").await);
    };
    write_copy_logged(&state, row.id, row.content_md.as_deref(), "").await;
    emit(
        &state,
        subjects::DIGEST_PUBLISHED,
        &row,
        DigestStatus::Published,
        None,
    )
    .await?;
    Ok(Json(row.view()?))
}

pub(crate) async fn get_mode(State(state): State<AppState>) -> ApiResult<DigestModeView> {
    let effective = effective::load(&state).await?;
    Ok(Json(DigestModeView {
        mode: effective.digest_mode,
        auto_publish_after_hours: effective.auto_publish_after_hours,
    }))
}

#[derive(Debug, Deserialize)]
pub(crate) struct ModeUpdate {
    mode: DigestMode,
    auto_publish_after_hours: Option<u32>,
    #[serde(default)]
    confirm: bool,
}

pub(crate) async fn put_mode(
    State(state): State<AppState>,
    ApiQuery(query): ApiQuery<ConfirmQuery>,
    ApiJson(body): ApiJson<ModeUpdate>,
) -> ApiResult<DigestModeView> {
    let current = effective::load(&state).await?;
    if body.mode == DigestMode::Auto && current.digest_mode != DigestMode::Auto {
        require_confirm(
            body.confirm || query.confirm,
            "enabling automatic publication",
        )?;
    }
    let hours = body
        .auto_publish_after_hours
        .unwrap_or(current.auto_publish_after_hours);
    if !(1..=168).contains(&hours) {
        return Err(ApiFailure::bad_request(
            "auto_publish_after_hours is between 1 and 168",
        ));
    }
    apply_mode(&state, body.mode, hours).await?;
    Ok(Json(DigestModeView {
        mode: body.mode,
        auto_publish_after_hours: hours,
    }))
}

/// Stores the mode. Leaving auto mode forgets the pending auto-publish times, so that a later
/// switch back never publishes drafts that were waiting before.
pub(crate) async fn apply_mode(
    state: &AppState,
    mode: DigestMode,
    hours: u32,
) -> Result<(), ApiFailure> {
    settings::set(&state.pool, keys::DIGEST_MODE, &mode).await?;
    settings::set(&state.pool, keys::DIGEST_AUTO_HOURS, &hours).await?;
    if mode == DigestMode::Manual {
        let cleared = store::clear_auto_publish(&state.pool).await?;
        if cleared > 0 {
            tracing::info!(cleared, "pending auto-publish times cleared");
        }
    }
    Ok(())
}

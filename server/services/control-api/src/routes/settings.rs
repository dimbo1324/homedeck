use axum::Json;
use axum::body::Bytes;
use axum::extract::State;
use server_common::api::{SettingsPatch, SettingsView};
use server_common::config::DigestMode;
use server_db::settings::{self, keys};

use crate::digests::routes::apply_mode;
use crate::effective;
use crate::failure::{ApiFailure, ApiResult};
use crate::input::{ApiQuery, ConfirmQuery, body_confirm, require_confirm};
use crate::schedules;
use crate::state::AppState;

async fn view(state: &AppState) -> Result<SettingsView, ApiFailure> {
    let effective = effective::load(state).await?;
    let schedules = schedules::all(&state.pool).await?;
    Ok(SettingsView {
        timezone: state.config.owner.timezone.clone(),
        digest_mode: effective.digest_mode,
        auto_publish_after_hours: effective.auto_publish_after_hours,
        default_target: effective.default_target,
        relevance_threshold: effective.relevance_threshold,
        schedules: schedules.iter().map(schedules::ScheduleRow::view).collect(),
    })
}

pub(crate) async fn get_settings(State(state): State<AppState>) -> ApiResult<SettingsView> {
    Ok(Json(view(&state).await?))
}

pub(crate) async fn patch_settings(
    State(state): State<AppState>,
    ApiQuery(query): ApiQuery<ConfirmQuery>,
    body: Bytes,
) -> ApiResult<SettingsView> {
    let patch: SettingsPatch = serde_json::from_slice(&body).map_err(|_| {
        ApiFailure::bad_request("the request body is not valid JSON for this endpoint")
    })?;
    let current = effective::load(&state).await?;

    if let Some(hours) = patch.auto_publish_after_hours
        && !(1..=168).contains(&hours)
    {
        return Err(ApiFailure::bad_request(
            "auto_publish_after_hours is between 1 and 168",
        ));
    }
    if let Some(threshold) = patch.relevance_threshold
        && !(0.0..=1.0).contains(&threshold)
    {
        return Err(ApiFailure::bad_request(
            "relevance_threshold is between 0 and 1",
        ));
    }
    if let Some(target) = &patch.default_target
        && (target.chars().count() > 200 || target.chars().any(char::is_control))
    {
        return Err(ApiFailure::bad_request(
            "default_target is too long or has control characters",
        ));
    }
    let enabling_auto =
        patch.digest_mode == Some(DigestMode::Auto) && current.digest_mode != DigestMode::Auto;
    if enabling_auto {
        require_confirm(
            query.confirm || body_confirm(&body),
            "enabling automatic publication",
        )?;
    }

    if patch.digest_mode.is_some() || patch.auto_publish_after_hours.is_some() {
        let mode = patch.digest_mode.unwrap_or(current.digest_mode);
        let hours = patch
            .auto_publish_after_hours
            .unwrap_or(current.auto_publish_after_hours);
        apply_mode(&state, mode, hours).await?;
    }
    if let Some(target) = &patch.default_target {
        settings::set(&state.pool, keys::DIGEST_DEFAULT_TARGET, &target.trim()).await?;
    }
    if let Some(threshold) = patch.relevance_threshold {
        settings::set(&state.pool, keys::RELEVANCE_THRESHOLD, &threshold).await?;
    }
    Ok(Json(view(&state).await?))
}

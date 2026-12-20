use axum::Extension;
use axum::extract::State;
use axum::http::StatusCode;
use server_common::api::AuditRecord;

use crate::auth::Caller;
use crate::failure::ApiFailure;
use crate::input::{ApiJson, clip, sanitize_for_audit};
use crate::state::AppState;

/// What the bot reports about itself (a stranger it ignored). The generic audit layer skips
/// this route, so the record is written once, under the actor that sent it.
pub(crate) async fn record(
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
    ApiJson(body): ApiJson<AuditRecord>,
) -> Result<StatusCode, ApiFailure> {
    let action = body.action.trim();
    if action.is_empty() || action.chars().count() > 100 || action.chars().any(char::is_control) {
        return Err(ApiFailure::bad_request(
            "the action is empty, too long or has control characters",
        ));
    }
    server_db::audit::record(
        &state.pool,
        &caller.actor,
        &caller.channel,
        action,
        sanitize_for_audit(body.params),
        &clip(&body.result, 200),
    )
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

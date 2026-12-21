use axum::Json;
use axum::extract::State;
use server_common::api::{Accepted, BotTokenReport, SecretsReport};

use crate::failure::{ApiFailure, ApiResult};
use crate::input::ApiJson;
use crate::secret_watch;
use crate::state::AppState;

/// What the daily check found about every secret that can be asked, and the owner's expiry
/// dates. Names and verdicts only.
pub(crate) async fn get_secrets(State(state): State<AppState>) -> ApiResult<SecretsReport> {
    secret_watch::statuses(&state)
        .await
        .map(Json)
        .map_err(ApiFailure::internal)
}

/// The bot's own check of its token: the control API has no way to Telegram.
pub(crate) async fn post_bot_token(
    State(state): State<AppState>,
    ApiJson(body): ApiJson<BotTokenReport>,
) -> ApiResult<Accepted> {
    secret_watch::record_bot_token(&state, &body)
        .await
        .map_err(ApiFailure::internal)?;
    Ok(Json(Accepted {
        accepted: true,
        detail: None,
        job_id: None,
    }))
}

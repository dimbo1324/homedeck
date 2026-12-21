use axum::extract::State;
use axum::{Extension, Json};
use server_common::api::{Confirm, SelfcheckPurge};

use crate::auth::Caller;
use crate::failure::ApiResult;
use crate::input::{ApiJson, require_confirm};
use crate::selfcheck;
use crate::state::AppState;

pub(crate) async fn purge(
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
    ApiJson(body): ApiJson<Confirm>,
) -> ApiResult<SelfcheckPurge> {
    require_confirm(body.confirm, "purging the self-check chat")?;
    Ok(Json(selfcheck::purge(&state, &caller).await?))
}

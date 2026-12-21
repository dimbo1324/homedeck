use axum::extract::State;
use axum::{Extension, Json};
use server_common::api::{
    CleanupOverview, CleanupPlan, CleanupPrepareRequest, CleanupResult, CleanupRunRequest,
};

use crate::auth::Caller;
use crate::cleanup;
use crate::failure::ApiResult;
use crate::input::ApiJson;
use crate::state::AppState;

pub(crate) async fn overview(State(state): State<AppState>) -> ApiResult<CleanupOverview> {
    Ok(Json(cleanup::overview(&state).await?))
}

pub(crate) async fn prepare(
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
    ApiJson(body): ApiJson<CleanupPrepareRequest>,
) -> ApiResult<CleanupPlan> {
    Ok(Json(cleanup::prepare(&state, &caller, body.targets).await?))
}

pub(crate) async fn run(
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
    ApiJson(body): ApiJson<CleanupRunRequest>,
) -> ApiResult<CleanupResult> {
    Ok(Json(cleanup::run(&state, &caller, body).await?))
}

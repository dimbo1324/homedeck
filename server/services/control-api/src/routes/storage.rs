use axum::extract::State;
use axum::{Extension, Json};
use server_common::api::{
    StorageOverview, StorageSwitchPlan, StorageSwitchPrepareRequest, StorageSwitchResult,
    StorageSwitchRunRequest,
};

use crate::auth::Caller;
use crate::failure::ApiResult;
use crate::input::ApiJson;
use crate::state::AppState;
use crate::storage;

pub(crate) async fn overview(State(state): State<AppState>) -> ApiResult<StorageOverview> {
    Ok(Json(storage::overview(&state).await?))
}

pub(crate) async fn prepare(
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
    ApiJson(body): ApiJson<StorageSwitchPrepareRequest>,
) -> ApiResult<StorageSwitchPlan> {
    Ok(Json(storage::prepare(&state, &caller, body).await?))
}

pub(crate) async fn run(
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
    ApiJson(body): ApiJson<StorageSwitchRunRequest>,
) -> ApiResult<StorageSwitchResult> {
    Ok(Json(storage::run(&state, &caller, body).await?))
}

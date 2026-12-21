use axum::Json;
use axum::extract::State;
use server_common::api::SpendingReport;

use crate::failure::{ApiFailure, ApiResult};
use crate::spending;
use crate::state::AppState;

/// Today's tokens per paid and free alias against the limits, and the state of the model chains.
pub(crate) async fn get_spending(State(state): State<AppState>) -> ApiResult<SpendingReport> {
    spending::report(&state)
        .await
        .map(Json)
        .map_err(ApiFailure::internal)
}

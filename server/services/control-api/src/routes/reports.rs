use axum::Json;
use axum::extract::State;
use serde::Deserialize;
use server_common::api::{MorningReport, WeeklyReport};

use crate::failure::{ApiFailure, ApiResult};
use crate::input::ApiQuery;
use crate::reports::{self, ReportError};
use crate::state::AppState;

#[derive(Debug, Default, Deserialize)]
pub(crate) struct ReportQuery {
    #[serde(default)]
    fresh: bool,
}

fn failure(error: ReportError) -> ApiFailure {
    ApiFailure::internal(error)
}

pub(crate) async fn morning(
    State(state): State<AppState>,
    ApiQuery(query): ApiQuery<ReportQuery>,
) -> ApiResult<MorningReport> {
    reports::morning(&state, query.fresh)
        .await
        .map(Json)
        .map_err(failure)
}

pub(crate) async fn weekly(
    State(state): State<AppState>,
    ApiQuery(query): ApiQuery<ReportQuery>,
) -> ApiResult<WeeklyReport> {
    reports::weekly(&state, query.fresh)
        .await
        .map(Json)
        .map_err(failure)
}

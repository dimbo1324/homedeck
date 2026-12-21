use axum::Json;
use axum::extract::State;
use server_common::api::MarkdownExportResult;

use crate::failure::{ApiFailure, ApiResult};
use crate::markdown_export;
use crate::state::AppState;

pub(crate) async fn markdown(State(state): State<AppState>) -> ApiResult<MarkdownExportResult> {
    markdown_export::run(&state)
        .await
        .map(Json)
        .map_err(ApiFailure::internal)
}

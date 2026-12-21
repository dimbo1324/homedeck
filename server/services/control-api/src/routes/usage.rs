use axum::Json;
use axum::extract::State;
use jiff::SignedDuration;
use jiff::Timestamp;
use serde::Deserialize;
use server_common::api::{UsageReport, UsageRow};
use server_db::to_db;
use sqlx::FromRow;

use crate::failure::{ApiFailure, ApiResult};
use crate::input::ApiQuery;
use crate::state::AppState;

#[derive(Debug, Deserialize)]
pub(crate) struct UsageQuery {
    period: Option<String>,
}

#[derive(FromRow)]
struct Row {
    provider: String,
    model_group: String,
    requests: i64,
    prompt_tokens: i64,
    completion_tokens: i64,
    failures: i64,
}

pub(crate) const USAGE_SQL: &str = "SELECT COALESCE(custom_llm_provider, '') AS provider,
                COALESCE(model_group, model, '') AS model_group,
                count(*)::bigint AS requests,
                COALESCE(sum(prompt_tokens), 0)::bigint AS prompt_tokens,
                COALESCE(sum(completion_tokens), 0)::bigint AS completion_tokens,
                (count(*) FILTER (WHERE metadata->>'status' = 'failure'))::bigint AS failures
         FROM \"LiteLLM_SpendLogs\"
         WHERE \"startTime\" >= ($1::timestamptz AT TIME ZONE 'UTC')
           AND \"startTime\" < ($2::timestamptz AT TIME ZONE 'UTC')
         GROUP BY 1, 2 ORDER BY requests DESC";

pub(crate) fn hours_for(period: &str) -> Option<i64> {
    match period {
        "day" => Some(24),
        "week" => Some(24 * 7),
        _ => None,
    }
}

/// LiteLLM's spend log, per provider and model group. The column names are LiteLLM's own
/// (`"LiteLLM_SpendLogs"`, `"startTime"`, `custom_llm_provider`, `model_group`) and are the part
/// most likely to change between its releases.
pub(crate) async fn get_usage(
    State(state): State<AppState>,
    ApiQuery(query): ApiQuery<UsageQuery>,
) -> ApiResult<UsageReport> {
    let hours = hours_for(query.period.as_deref().unwrap_or("day"))
        .ok_or_else(|| ApiFailure::bad_request("period is `day` or `week`"))?;
    let to = Timestamp::now();
    let from = to
        .checked_sub(SignedDuration::from_hours(hours))
        .map_err(ApiFailure::internal)?;
    usage_between(&state, from, to).await.map(Json)
}

/// The spend log from `from` to `to`; the morning report reads it too.
pub(crate) async fn usage_between(
    state: &AppState,
    from: Timestamp,
    to: Timestamp,
) -> Result<UsageReport, ApiFailure> {
    let rows: Vec<Row> = sqlx::query_as(USAGE_SQL)
        .bind(to_db(from))
        .bind(to_db(to))
        .fetch_all(&state.litellm)
        .await
        .map_err(|error| {
            tracing::warn!(%error, "the LiteLLM spend log could not be read");
            ApiFailure::upstream("the LiteLLM spend log could not be read")
        })?;
    Ok(UsageReport {
        from,
        to,
        rows: rows
            .into_iter()
            .map(|row| UsageRow {
                provider: row.provider,
                model_group: row.model_group,
                requests: row.requests,
                prompt_tokens: row.prompt_tokens,
                completion_tokens: row.completion_tokens,
                failures: row.failures,
            })
            .collect(),
    })
}

#[cfg(test)]
mod tests;

use axum::Json;
use axum::extract::State;
use serde_json::Value;
use server_common::api::{MediaQueues, MediaStatusCount, RecentError};
use server_db::from_db;
use sqlx::FromRow;

use crate::failure::ApiResult;
use crate::input::clip;
use crate::queues;
use crate::state::AppState;

const RECENT: usize = 10;
const ERROR_CHARS: usize = 300;

#[derive(FromRow)]
struct CountRow {
    kind: String,
    status: String,
    count: i64,
    reason: Option<String>,
}

#[derive(FromRow)]
struct FailedJob {
    at: jiff_sqlx::Timestamp,
    subject: String,
    payload: Option<Value>,
    error: String,
}

#[derive(FromRow)]
struct FailedMedia {
    at: jiff_sqlx::Timestamp,
    kind: String,
    chat_id: i64,
    msg_id: i64,
    error: Option<String>,
}

fn counts(rows: Vec<CountRow>) -> Vec<MediaStatusCount> {
    rows.into_iter()
        .map(|row| MediaStatusCount {
            kind: row.kind,
            status: row.status,
            count: row.count,
            reason: row.reason,
        })
        .collect()
}

/// An identifier for a failed event: the file hash, the link hash, or the message.
fn job_key(payload: &Option<Value>) -> String {
    let inner = payload.as_ref().and_then(|value| value.get("payload"));
    let text = |name: &str| {
        inner
            .and_then(|value| value.get(name))
            .and_then(Value::as_str)
    };
    if let Some(hash) = text("sha256").or_else(|| text("url_hash")) {
        return hash.to_string();
    }
    let number = |name: &str| {
        inner
            .and_then(|value| value.get(name))
            .and_then(Value::as_i64)
    };
    match (number("chat_id"), number("msg_id")) {
        (Some(chat), Some(message)) => format!("{chat}:{message}"),
        _ => String::new(),
    }
}

pub(crate) async fn get_queues(State(state): State<AppState>) -> ApiResult<MediaQueues> {
    let by_status: Vec<CountRow> = sqlx::query_as(
        "SELECT type AS kind, status, count(*) AS count,
                CASE WHEN status = 'deferred' THEN coalesce(error, 'night_window') END AS reason
         FROM message_media GROUP BY 1, 2, 4 ORDER BY 1, 2, 4",
    )
    .fetch_all(&state.pool)
    .await?;
    let links: Vec<CountRow> = sqlx::query_as(
        "SELECT 'link' AS kind, status, count(*) AS count, NULL::text AS reason
         FROM links GROUP BY status ORDER BY status",
    )
    .fetch_all(&state.pool)
    .await?;
    let failed_jobs: Vec<FailedJob> = sqlx::query_as(
        "SELECT at, subject, payload, error FROM failed_jobs
         WHERE stream IN ('MEDIA', 'LINK', 'ENRICH') ORDER BY at DESC LIMIT 10",
    )
    .fetch_all(&state.pool)
    .await?;
    let failed_media: Vec<FailedMedia> = sqlx::query_as(
        "SELECT updated_at AS at, type AS kind, chat_id, msg_id, error FROM message_media
         WHERE status = 'failed' ORDER BY updated_at DESC LIMIT 10",
    )
    .fetch_all(&state.pool)
    .await?;

    let mut recent: Vec<RecentError> = failed_jobs
        .into_iter()
        .map(|job| RecentError {
            at: from_db(job.at),
            stage: job.subject,
            key: job_key(&job.payload),
            error: clip(&job.error, ERROR_CHARS),
        })
        .chain(failed_media.into_iter().map(|media| RecentError {
            at: from_db(media.at),
            stage: media.kind,
            key: format!("{}:{}", media.chat_id, media.msg_id),
            error: clip(&media.error.unwrap_or_default(), ERROR_CHARS),
        }))
        .collect();
    recent.sort_by_key(|item| std::cmp::Reverse(item.at));
    recent.truncate(RECENT);

    Ok(Json(MediaQueues {
        queues: queues::depths(&state.bus, &queues::MEDIA).await,
        by_status: counts(by_status),
        links_by_status: counts(links),
        recent_errors: recent,
    }))
}

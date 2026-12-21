//! `message_media` and `media_blobs` as the transcriber uses them.

use server_common::events::{MediaJob, MediaType};
use server_common::storage::PART_OFFLINE_REASON;
use server_db::{from_db, to_db};
use sqlx::PgPool;

pub(crate) type Result<T> = std::result::Result<T, sqlx::Error>;

pub(crate) struct Blob {
    pub(crate) text: String,
    pub(crate) lang: Option<String>,
    pub(crate) model: String,
}

/// The transcript already made for this file content (F-TR-5).
pub(crate) async fn blob(pool: &PgPool, sha256: &str) -> Result<Option<Blob>> {
    let row: Option<(Option<String>, Option<String>, Option<String>)> = sqlx::query_as(
        "SELECT text, lang, model FROM media_blobs WHERE sha256 = $1 AND kind = 'transcript'",
    )
    .bind(sha256)
    .fetch_optional(pool)
    .await?;
    Ok(row.and_then(|(text, lang, model)| {
        Some(Blob {
            text: text?,
            lang,
            model: model.unwrap_or_else(|| "unknown".to_string()),
        })
    }))
}

pub(crate) async fn lang_hint(pool: &PgPool, chat_id: i64) -> Result<Option<String>> {
    let row: Option<(Option<String>,)> =
        sqlx::query_as("SELECT lang_hint FROM chats WHERE chat_id = $1")
            .bind(chat_id)
            .fetch_optional(pool)
            .await?;
    Ok(row.and_then(|(hint,)| hint))
}

const UPSERT_STATE: &str = "INSERT INTO message_media
        (chat_id, msg_id, date, type, mime, file_path, sha256, size, duration, status, text, model, processed_at, error)
     VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10::text, $11, $12,
             CASE WHEN $10::text = 'done' THEN now() END, $13)
     ON CONFLICT (chat_id, msg_id) DO UPDATE SET
        status = EXCLUDED.status,
        text = CASE WHEN EXCLUDED.status = 'done' THEN EXCLUDED.text ELSE message_media.text END,
        model = CASE WHEN EXCLUDED.status = 'done' THEN EXCLUDED.model ELSE message_media.model END,
        processed_at = CASE WHEN EXCLUDED.status = 'done' THEN now() ELSE message_media.processed_at END,
        error = EXCLUDED.error,
        attempts = message_media.attempts + CASE WHEN EXCLUDED.status = 'failed' THEN 1 ELSE 0 END,
        duration = COALESCE(EXCLUDED.duration, message_media.duration),
        sha256 = COALESCE(message_media.sha256, EXCLUDED.sha256),
        file_path = COALESCE(message_media.file_path, EXCLUDED.file_path),
        updated_at = now()";

async fn set_state(
    pool: &PgPool,
    job: &MediaJob,
    status: &str,
    text: Option<&str>,
    model: Option<&str>,
    error: Option<&str>,
) -> Result<()> {
    sqlx::query(UPSERT_STATE)
        .bind(job.chat_id)
        .bind(job.msg_id)
        .bind(to_db(job.date))
        .bind(job.media_type.as_str())
        .bind(&job.mime)
        .bind(&job.file_path)
        .bind(&job.sha256)
        .bind(job.size.and_then(|size| i64::try_from(size).ok()))
        .bind(job.duration_s)
        .bind(status)
        .bind(text)
        .bind(model)
        .bind(error)
        .execute(pool)
        .await?;
    Ok(())
}

pub(crate) async fn mark_deferred(
    pool: &PgPool,
    job: &MediaJob,
    duration: Option<f64>,
) -> Result<()> {
    let mut job = job.clone();
    job.duration_s = duration.or(job.duration_s);
    set_state(pool, &job, "deferred", None, None, None).await
}

/// The recording's file is in a part that is not online: the row waits, `deferred` with the
/// reason, and is never failed. [`waiting_for_part`] hands it out again.
pub(crate) async fn mark_waiting(pool: &PgPool, job: &MediaJob) -> Result<()> {
    set_state(pool, job, "deferred", None, None, Some(PART_OFFLINE_REASON)).await
}

pub(crate) async fn mark_failed(pool: &PgPool, job: &MediaJob, error: &str) -> Result<()> {
    let error: String = error.chars().take(500).collect();
    set_state(pool, job, "failed", None, None, Some(&error)).await
}

/// Writes the transcript to the message and, for a fresh one, to the blob table, together.
pub(crate) async fn finish(
    pool: &PgPool,
    job: &MediaJob,
    text: &str,
    lang: Option<&str>,
    model: &str,
    save_blob: bool,
) -> Result<()> {
    let mut tx = pool.begin().await?;
    if save_blob {
        sqlx::query(
            "INSERT INTO media_blobs (sha256, kind, text, lang, model, processed_at)
             VALUES ($1, 'transcript', $2, $3, $4, now())
             ON CONFLICT (sha256) DO UPDATE SET
                kind = EXCLUDED.kind, text = EXCLUDED.text, lang = EXCLUDED.lang,
                model = EXCLUDED.model, processed_at = now()",
        )
        .bind(&job.sha256)
        .bind(text)
        .bind(lang)
        .bind(model)
        .execute(&mut *tx)
        .await?;
    }
    sqlx::query(UPSERT_STATE)
        .bind(job.chat_id)
        .bind(job.msg_id)
        .bind(to_db(job.date))
        .bind(job.media_type.as_str())
        .bind(&job.mime)
        .bind(&job.file_path)
        .bind(&job.sha256)
        .bind(job.size.and_then(|size| i64::try_from(size).ok()))
        .bind(job.duration_s)
        .bind("done")
        .bind(text)
        .bind(model)
        .bind(Option::<&str>::None)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(())
}

type DeferredRow = (
    i64,
    i64,
    jiff_sqlx::Timestamp,
    String,
    Option<String>,
    String,
    String,
    Option<i64>,
    Option<f64>,
    Option<String>,
);

fn job_of(row: DeferredRow) -> MediaJob {
    let (chat_id, msg_id, date, kind, mime, file_path, sha256, size, duration, lang_hint) = row;
    MediaJob {
        chat_id,
        msg_id,
        date: from_db(date),
        media_type: MediaType::parse(&kind),
        file_path,
        sha256,
        mime,
        size: size.and_then(|size| u64::try_from(size).ok()),
        duration_s: duration,
        grouped_id: None,
        lang_hint,
        candidate: false,
    }
}

const DEFERRED_COLUMNS: &str = "SELECT mm.chat_id, mm.msg_id, mm.date, mm.type, mm.mime,
        mm.file_path, mm.sha256, mm.size, mm.duration, c.lang_hint
     FROM message_media mm LEFT JOIN chats c ON c.chat_id = mm.chat_id
     WHERE mm.status = 'deferred' AND mm.file_path IS NOT NULL AND mm.sha256 IS NOT NULL";

/// The oldest recording waiting for the night, if any. One that waits for a part is not
/// among them: it is not a question of the clock.
pub(crate) async fn next_deferred(pool: &PgPool) -> Result<Option<MediaJob>> {
    let sql = format!(
        "{DEFERRED_COLUMNS} AND mm.error IS DISTINCT FROM $1 ORDER BY mm.date, mm.msg_id LIMIT 1"
    );
    let row: Option<DeferredRow> = sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(PART_OFFLINE_REASON)
        .fetch_optional(pool)
        .await?;
    Ok(row.map(job_of))
}

/// Up to `limit` recordings waiting for a part to come back, oldest first. The pictures and
/// documents that wait for the same reason are the vision service's. Rows of the parts in
/// `offline` are left out of the selection itself, so that many rows of a part that stays away
/// never crowd out those of a part that is back.
pub(crate) async fn waiting_for_part(
    pool: &PgPool,
    limit: i64,
    offline: &[i32],
) -> Result<Vec<MediaJob>> {
    let sql = format!(
        "{DEFERRED_COLUMNS} AND mm.error = $1 AND mm.type IN ('voice', 'video_note', 'audio')
         AND hd_media_part(mm.file_path) <> ALL($3::int[])
         ORDER BY mm.date, mm.msg_id LIMIT $2"
    );
    let rows: Vec<DeferredRow> = sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(PART_OFFLINE_REASON)
        .bind(limit)
        .bind(offline.to_vec())
        .fetch_all(pool)
        .await?;
    Ok(rows.into_iter().map(job_of).collect())
}

#[cfg(test)]
mod tests;

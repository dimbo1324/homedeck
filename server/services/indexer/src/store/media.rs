//! `message_media`: what a message announces, and the files the collector saved.

use std::collections::HashMap;

use jiff::Timestamp;
use server_db::to_db;
use sqlx::{PgConnection, Postgres, QueryBuilder};

use crate::error::Result;
use crate::rows::MediaMeta;

const ROWS_PER_STATEMENT: usize = 500;

/// Rows announced by message records. They stay `skipped` (nothing to process) until a
/// file is saved for them.
pub(crate) async fn upsert_meta(conn: &mut PgConnection, rows: &[MediaMeta]) -> Result<()> {
    let mut latest: HashMap<(i64, i64), &MediaMeta> = HashMap::new();
    for row in rows {
        latest.insert((row.chat_id, row.msg_id), row);
    }
    let rows: Vec<&MediaMeta> = latest.into_values().collect();
    for chunk in rows.chunks(ROWS_PER_STATEMENT) {
        let mut builder: QueryBuilder<Postgres> = QueryBuilder::new(
            "INSERT INTO message_media (chat_id, msg_id, date, type, mime, size, duration, status) ",
        );
        builder.push_values(chunk, |mut tuple, row| {
            tuple
                .push_bind(row.chat_id)
                .push_bind(row.msg_id)
                .push_bind(to_db(row.date))
                .push_bind(&row.kind)
                .push_bind(&row.mime)
                .push_bind(row.size)
                .push_bind(row.duration);
            tuple.push("'skipped'");
        });
        builder.push(
            " ON CONFLICT (chat_id, msg_id) DO UPDATE SET
                date = EXCLUDED.date, type = EXCLUDED.type,
                mime = COALESCE(EXCLUDED.mime, message_media.mime),
                size = COALESCE(message_media.size, EXCLUDED.size),
                duration = COALESCE(EXCLUDED.duration, message_media.duration),
                updated_at = now()",
        );
        builder.build().execute(&mut *conn).await?;
    }
    Ok(())
}

/// What the message a saved file belongs to says about it.
#[derive(Debug, Clone)]
pub(crate) struct MessageContext {
    pub(crate) date: Timestamp,
    pub(crate) grouped_id: Option<i64>,
    pub(crate) kind: Option<String>,
    pub(crate) mime: Option<String>,
    pub(crate) duration: Option<f64>,
}

/// `chat_id, msg_id, date, grouped_id, type, mime, duration`.
type ContextRow = (
    i64,
    i64,
    jiff_sqlx::Timestamp,
    Option<i64>,
    Option<String>,
    Option<String>,
    Option<f64>,
);

pub(crate) async fn message_context(
    conn: &mut PgConnection,
    keys: &[(i64, i64)],
) -> Result<HashMap<(i64, i64), MessageContext>> {
    if keys.is_empty() {
        return Ok(HashMap::new());
    }
    let chat_ids: Vec<i64> = keys.iter().map(|key| key.0).collect();
    let msg_ids: Vec<i64> = keys.iter().map(|key| key.1).collect();
    let rows: Vec<ContextRow> = sqlx::query_as(
        "SELECT k.chat_id, k.msg_id, m.date, m.grouped_id, mm.type, mm.mime, mm.duration
         FROM UNNEST($1::bigint[], $2::bigint[]) AS k(chat_id, msg_id)
         JOIN messages m ON m.chat_id = k.chat_id AND m.msg_id = k.msg_id
         LEFT JOIN message_media mm ON mm.chat_id = k.chat_id AND mm.msg_id = k.msg_id",
    )
    .bind(chat_ids)
    .bind(msg_ids)
    .fetch_all(&mut *conn)
    .await?;
    Ok(rows
        .into_iter()
        .map(
            |(chat_id, msg_id, date, grouped_id, kind, mime, duration)| {
                (
                    (chat_id, msg_id),
                    MessageContext {
                        date: date.to_jiff(),
                        grouped_id,
                        kind,
                        mime,
                        duration,
                    },
                )
            },
        )
        .collect())
}

#[derive(Debug, Clone)]
pub(crate) struct SavedUpsert {
    pub(crate) chat_id: i64,
    pub(crate) msg_id: i64,
    pub(crate) date: Timestamp,
    pub(crate) kind: String,
    pub(crate) mime: Option<String>,
    pub(crate) file_path: String,
    pub(crate) sha256: String,
    pub(crate) size: i64,
    pub(crate) duration: Option<f64>,
    /// `pending` for a type somebody processes, `skipped` otherwise.
    pub(crate) status: &'static str,
}

/// Records saved files. A file recorded by a newer part is not replaced by an older part's
/// record (`hd_media_part`, migration 0009); such a row is not returned, so it publishes no job.
///
/// Records saved files. A row already `done` for the same content stays done; a changed
/// file loses the text of the old one and is processed again. Returns each row's status
/// afterwards, so that only `pending` ones are published: a replay after a crash finds
/// them still pending and publishes them again.
pub(crate) async fn upsert_saved(
    conn: &mut PgConnection,
    rows: &[SavedUpsert],
) -> Result<HashMap<(i64, i64), String>> {
    let same = "message_media.sha256 IS NOT DISTINCT FROM EXCLUDED.sha256";
    let same_done = format!("({same} AND message_media.status = 'done')");
    let mut statuses = HashMap::new();
    for chunk in rows.chunks(ROWS_PER_STATEMENT) {
        let mut builder: QueryBuilder<Postgres> = QueryBuilder::new(
            "INSERT INTO message_media (chat_id, msg_id, date, type, mime, file_path, sha256, \
             size, duration, status) ",
        );
        builder.push_values(chunk, |mut tuple, row| {
            tuple
                .push_bind(row.chat_id)
                .push_bind(row.msg_id)
                .push_bind(to_db(row.date))
                .push_bind(&row.kind)
                .push_bind(&row.mime)
                .push_bind(&row.file_path)
                .push_bind(&row.sha256)
                .push_bind(row.size)
                .push_bind(row.duration)
                .push_bind(row.status);
        });
        builder.push(format!(
            " ON CONFLICT (chat_id, msg_id) DO UPDATE SET
                date = EXCLUDED.date, type = EXCLUDED.type,
                mime = COALESCE(EXCLUDED.mime, message_media.mime),
                file_path = EXCLUDED.file_path, size = EXCLUDED.size,
                duration = COALESCE(EXCLUDED.duration, message_media.duration),
                status = CASE WHEN {same_done} THEN 'done' ELSE EXCLUDED.status END,
                text = CASE WHEN {same} THEN message_media.text ELSE NULL END,
                description = CASE WHEN {same} THEN message_media.description ELSE NULL END,
                model = CASE WHEN {same_done} THEN message_media.model ELSE NULL END,
                processed_at = CASE WHEN {same_done} THEN message_media.processed_at ELSE NULL END,
                error = CASE WHEN {same_done} THEN message_media.error ELSE NULL END,
                sha256 = EXCLUDED.sha256,
                updated_at = now()
             WHERE hd_media_part(message_media.file_path) <= hd_media_part(EXCLUDED.file_path)
             RETURNING chat_id, msg_id, status"
        ));
        let returned: Vec<(i64, i64, String)> =
            builder.build_query_as().fetch_all(&mut *conn).await?;
        statuses.extend(returned.into_iter().map(|(c, m, s)| ((c, m), s)));
    }
    Ok(statuses)
}

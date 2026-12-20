//! Removing what the archive no longer holds (a trim, a rewritten part).

use sqlx::PgConnection;

use crate::error::Result;

const CASCADE: &str =
    "m AS (DELETE FROM message_media WHERE chat_id = $1 AND msg_id IN (SELECT msg_id FROM gone)),
     l AS (DELETE FROM message_links WHERE chat_id = $1 AND msg_id IN (SELECT msg_id FROM gone)),
     e AS (DELETE FROM embeddings WHERE chat_id = $1 AND msg_id IN (SELECT msg_id FROM gone))
     SELECT count(*) FROM gone";

/// Rows of a part the part no longer lists: messages cut out of it by a trim.
pub(crate) async fn drop_unlisted(
    conn: &mut PgConnection,
    chat_id: i64,
    part_key: &str,
    keep: Vec<i64>,
) -> Result<i64> {
    let sql = format!(
        "WITH gone AS (DELETE FROM messages WHERE chat_id = $1 AND archive_part = $2
                         AND msg_id <> ALL($3) RETURNING msg_id), {CASCADE}"
    );
    let (count,): (i64,) = sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(chat_id)
        .bind(part_key)
        .bind(keep)
        .fetch_one(&mut *conn)
        .await?;
    Ok(count)
}

/// Rows that belong to parts that no longer exist.
pub(crate) async fn drop_parts(
    conn: &mut PgConnection,
    chat_id: i64,
    part_keys: Vec<String>,
) -> Result<i64> {
    let sql = format!(
        "WITH gone AS (DELETE FROM messages WHERE chat_id = $1 AND archive_part = ANY($2)
                         RETURNING msg_id), {CASCADE}"
    );
    let (count,): (i64,) = sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(chat_id)
        .bind(part_keys)
        .fetch_one(&mut *conn)
        .await?;
    Ok(count)
}

/// Every row of a chat dated in the UTC month that starts at `month_start` (epoch seconds).
pub(crate) async fn drop_month(
    conn: &mut PgConnection,
    chat_id: i64,
    month_start: i64,
) -> Result<i64> {
    let sql = format!(
        "WITH gone AS (DELETE FROM messages WHERE chat_id = $1
                         AND date >= to_timestamp($2)
                         AND date < (to_timestamp($2) AT TIME ZONE 'UTC' + interval '1 month') AT TIME ZONE 'UTC'
                         RETURNING msg_id), {CASCADE}"
    );
    let (count,): (i64,) = sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(chat_id)
        .bind(month_start)
        .fetch_one(&mut *conn)
        .await?;
    Ok(count)
}

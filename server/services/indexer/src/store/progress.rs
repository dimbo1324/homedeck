//! `archive_progress` (how far each part was read) and `archive_state` (what `state.json`
//! last said). A progress row with no checksums is a reset: the part is read again whole.

use std::collections::HashMap;

use sqlx::PgPool;

use crate::cursor::Mark;
use crate::error::Result;

#[derive(Debug, Clone, sqlx::FromRow)]
pub(crate) struct ProgressRow {
    pub(crate) part: String,
    pub(crate) bytes_indexed: i64,
    pub(crate) records_indexed: i64,
    pub(crate) head_crc: Option<i64>,
    pub(crate) tail_crc: Option<i64>,
}

impl ProgressRow {
    /// The mark to resume from; `None` for a reset row.
    pub(crate) fn mark(&self) -> Option<Mark> {
        Some(Mark {
            offset: u64::try_from(self.bytes_indexed).ok()?,
            head_crc: u32::try_from(self.head_crc?).ok()?,
            tail_crc: u32::try_from(self.tail_crc?).ok()?,
        })
    }
}

pub(crate) async fn load(pool: &PgPool, chat_id: i64) -> Result<Vec<ProgressRow>> {
    Ok(sqlx::query_as(
        "SELECT part, bytes_indexed, records_indexed, head_crc, tail_crc
         FROM archive_progress WHERE chat_id = $1 ORDER BY part",
    )
    .bind(chat_id)
    .fetch_all(pool)
    .await?)
}

/// Every chat's rows, for the check whether a sealed part was read to the end.
pub(crate) async fn load_all(pool: &PgPool) -> Result<HashMap<i64, Vec<ProgressRow>>> {
    type Row = (i64, String, i64, i64, Option<i64>, Option<i64>);
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT chat_id, part, bytes_indexed, records_indexed, head_crc, tail_crc
         FROM archive_progress",
    )
    .fetch_all(pool)
    .await?;
    let mut grouped: HashMap<i64, Vec<ProgressRow>> = HashMap::new();
    for (chat_id, part, bytes_indexed, records_indexed, head_crc, tail_crc) in rows {
        grouped.entry(chat_id).or_default().push(ProgressRow {
            part,
            bytes_indexed,
            records_indexed,
            head_crc,
            tail_crc,
        });
    }
    Ok(grouped)
}

pub(crate) async fn save(
    pool: &PgPool,
    chat_id: i64,
    part: &str,
    mark: Mark,
    records: u64,
) -> Result<()> {
    sqlx::query(
        "INSERT INTO archive_progress (chat_id, part, bytes_indexed, records_indexed, head_crc, tail_crc)
         VALUES ($1, $2, $3, $4, $5, $6)
         ON CONFLICT (chat_id, part) DO UPDATE SET
            bytes_indexed = EXCLUDED.bytes_indexed, records_indexed = EXCLUDED.records_indexed,
            head_crc = EXCLUDED.head_crc, tail_crc = EXCLUDED.tail_crc, updated_at = now()",
    )
    .bind(chat_id)
    .bind(part)
    .bind(i64::try_from(mark.offset).unwrap_or(i64::MAX))
    .bind(i64::try_from(records).unwrap_or(i64::MAX))
    .bind(i64::from(mark.head_crc))
    .bind(i64::from(mark.tail_crc))
    .execute(pool)
    .await?;
    Ok(())
}

/// Marks parts to be read again whole, creating the row where there is none.
pub(crate) async fn reset_parts(pool: &PgPool, chat_id: i64, parts: Vec<String>) -> Result<()> {
    sqlx::query(
        "INSERT INTO archive_progress (chat_id, part, bytes_indexed, records_indexed, head_crc, tail_crc)
         SELECT $1, p, 0, 0, NULL, NULL FROM UNNEST($2::text[]) AS p
         ON CONFLICT (chat_id, part) DO UPDATE SET
            bytes_indexed = 0, records_indexed = 0, head_crc = NULL, tail_crc = NULL, updated_at = now()",
    )
    .bind(chat_id)
    .bind(parts)
    .execute(pool)
    .await?;
    Ok(())
}

/// Reindex: resets the progress of a chat (or of all) from a month on, in every part, and
/// forgets what `state.json` said so the chat is looked at again. A part's number in front of
/// its name (`p2:`) does not take part in the comparison with the month. Returns the parts
/// reset.
pub(crate) async fn reset_scope(
    pool: &PgPool,
    chat_id: Option<i64>,
    from_month: Option<&str>,
) -> Result<u64> {
    let mut tx = pool.begin().await?;
    let reset = sqlx::query(
        "UPDATE archive_progress SET bytes_indexed = 0, records_indexed = 0,
                head_crc = NULL, tail_crc = NULL, updated_at = now()
         WHERE ($1::bigint IS NULL OR chat_id = $1)
           AND ($2::text IS NULL
                OR regexp_replace(part, '^p[0-9]+:', '') >= $2 COLLATE \"C\")",
    )
    .bind(chat_id)
    .bind(from_month)
    .execute(&mut *tx)
    .await?
    .rows_affected();
    sqlx::query(
        "UPDATE archive_state SET state_hash = '' WHERE ($1::bigint IS NULL OR chat_id = $1)",
    )
    .bind(chat_id)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(reset)
}

pub(crate) async fn delete_parts(pool: &PgPool, chat_id: i64, parts: Vec<String>) -> Result<()> {
    sqlx::query("DELETE FROM archive_progress WHERE chat_id = $1 AND part = ANY($2)")
        .bind(chat_id)
        .bind(parts)
        .execute(pool)
        .await?;
    Ok(())
}

pub(crate) async fn state_hashes(pool: &PgPool) -> Result<HashMap<i64, String>> {
    let rows: Vec<(i64, String)> = sqlx::query_as("SELECT chat_id, state_hash FROM archive_state")
        .fetch_all(pool)
        .await?;
    Ok(rows.into_iter().collect())
}

pub(crate) async fn save_state(
    pool: &PgPool,
    chat_id: i64,
    folder: &str,
    hash: &str,
    chunks: serde_json::Value,
) -> Result<()> {
    sqlx::query(
        "INSERT INTO archive_state (chat_id, folder, state_hash, chunks) VALUES ($1, $2, $3, $4)
         ON CONFLICT (chat_id) DO UPDATE SET
            folder = EXCLUDED.folder, state_hash = EXCLUDED.state_hash,
            chunks = EXCLUDED.chunks, seen_at = now()",
    )
    .bind(chat_id)
    .bind(folder)
    .bind(hash)
    .bind(chunks)
    .execute(pool)
    .await?;
    Ok(())
}

pub(crate) async fn invalidate_state(pool: &PgPool, chat_ids: Vec<i64>) -> Result<()> {
    sqlx::query("UPDATE archive_state SET state_hash = '' WHERE chat_id = ANY($1)")
        .bind(chat_ids)
        .execute(pool)
        .await?;
    Ok(())
}

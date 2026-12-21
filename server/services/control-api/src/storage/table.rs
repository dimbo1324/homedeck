//! `storage_parts` (migration 0009): what the registry said and what each part held when the
//! control API last looked. The registry wins on any disagreement.

use std::collections::HashMap;

use jiff::Timestamp;
use server_db::{from_db, to_db};
use sqlx::PgPool;

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Row {
    pub(crate) number: u32,
    pub(crate) host_path: String,
    pub(crate) attached: bool,
    pub(crate) online: bool,
    pub(crate) active_for: Vec<String>,
    pub(crate) opened_at: Option<Timestamp>,
    pub(crate) chats: i64,
    pub(crate) messages: i64,
    pub(crate) bytes: i64,
    pub(crate) first_at: Option<Timestamp>,
    pub(crate) last_at: Option<Timestamp>,
    pub(crate) last_seen_at: Option<Timestamp>,
    pub(crate) offline_since: Option<Timestamp>,
}

type Stored = (
    i32,
    String,
    bool,
    bool,
    Vec<String>,
    Option<jiff_sqlx::Timestamp>,
    i32,
    i64,
    i64,
    Option<jiff_sqlx::Timestamp>,
    Option<jiff_sqlx::Timestamp>,
    Option<jiff_sqlx::Timestamp>,
    Option<jiff_sqlx::Timestamp>,
);

pub(crate) async fn load(pool: &PgPool) -> Result<HashMap<u32, Row>, sqlx::Error> {
    let rows: Vec<Stored> = sqlx::query_as(
        "SELECT number, host_path, attached, online, active_for, opened_at, chats, messages,
                bytes, first_at, last_at, last_seen_at, offline_since
         FROM storage_parts",
    )
    .fetch_all(pool)
    .await?;
    Ok(rows
        .into_iter()
        .filter_map(|row| {
            let number = u32::try_from(row.0).ok()?;
            Some((
                number,
                Row {
                    number,
                    host_path: row.1,
                    attached: row.2,
                    online: row.3,
                    active_for: row.4,
                    opened_at: row.5.map(from_db),
                    chats: i64::from(row.6),
                    messages: row.7,
                    bytes: row.8,
                    first_at: row.9.map(from_db),
                    last_at: row.10.map(from_db),
                    last_seen_at: row.11.map(from_db),
                    offline_since: row.12.map(from_db),
                },
            ))
        })
        .collect())
}

pub(crate) async fn save(pool: &PgPool, row: &Row) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO storage_parts (number, host_path, attached, online, active_for, opened_at,
                chats, messages, bytes, first_at, last_at, last_seen_at, offline_since, updated_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, now())
         ON CONFLICT (number) DO UPDATE SET
            host_path = EXCLUDED.host_path, attached = EXCLUDED.attached,
            online = EXCLUDED.online, active_for = EXCLUDED.active_for,
            opened_at = EXCLUDED.opened_at, chats = EXCLUDED.chats,
            messages = EXCLUDED.messages, bytes = EXCLUDED.bytes, first_at = EXCLUDED.first_at,
            last_at = EXCLUDED.last_at, last_seen_at = EXCLUDED.last_seen_at,
            offline_since = EXCLUDED.offline_since, updated_at = now()",
    )
    .bind(i32::try_from(row.number).unwrap_or(i32::MAX))
    .bind(&row.host_path)
    .bind(row.attached)
    .bind(row.online)
    .bind(&row.active_for)
    .bind(row.opened_at.map(to_db))
    .bind(i32::try_from(row.chats).unwrap_or(i32::MAX))
    .bind(row.messages)
    .bind(row.bytes)
    .bind(row.first_at.map(to_db))
    .bind(row.last_at.map(to_db))
    .bind(row.last_seen_at.map(to_db))
    .bind(row.offline_since.map(to_db))
    .execute(pool)
    .await?;
    Ok(())
}

/// A part the registry no longer lists has no row.
pub(crate) async fn retain(pool: &PgPool, numbers: Vec<i32>) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM storage_parts WHERE number <> ALL($1::int[])")
        .bind(numbers)
        .execute(pool)
        .await?;
    Ok(())
}

/// What the database holds of one part: chats, messages, the first and last date.
pub(crate) async fn held(
    pool: &PgPool,
    number: u32,
) -> Result<(i64, i64, Option<Timestamp>, Option<Timestamp>), sqlx::Error> {
    let (chats, messages, first, last): (
        i64,
        i64,
        Option<jiff_sqlx::Timestamp>,
        Option<jiff_sqlx::Timestamp>,
    ) = sqlx::query_as(
        "SELECT count(DISTINCT chat_id)::bigint, count(*)::bigint, min(date), max(date)
         FROM messages WHERE hd_part_number(archive_part) = $1",
    )
    .bind(i32::try_from(number).unwrap_or(i32::MAX))
    .fetch_one(pool)
    .await?;
    Ok((chats, messages, first.map(from_db), last.map(from_db)))
}

//! `message_links` and `links`.

use std::collections::{HashMap, HashSet};

use jiff::{Span, Timestamp};
use server_common::events::LinkResult;
use server_db::to_db;
use sqlx::{PgConnection, PgPool, Postgres, QueryBuilder};

use crate::error::Result;

const ROWS_PER_STATEMENT: usize = 1000;
const LINK_TTL_DAYS: i64 = 30;

#[derive(Debug, Clone)]
pub(crate) struct MessageLink {
    pub(crate) chat_id: i64,
    pub(crate) msg_id: i64,
    pub(crate) date: Timestamp,
    pub(crate) url_hash: String,
    pub(crate) internal: Option<(i64, i64)>,
}

pub(crate) async fn upsert_message_links(
    conn: &mut PgConnection,
    rows: Vec<MessageLink>,
) -> Result<()> {
    let mut unique: HashMap<(i64, i64, String), MessageLink> = HashMap::new();
    for row in rows {
        unique.insert((row.chat_id, row.msg_id, row.url_hash.clone()), row);
    }
    let rows: Vec<MessageLink> = unique.into_values().collect();
    for chunk in rows.chunks(ROWS_PER_STATEMENT) {
        let mut builder: QueryBuilder<'_, Postgres> = QueryBuilder::new(
            "INSERT INTO message_links (chat_id, msg_id, url_hash, date, internal_chat_id, \
             internal_msg_id) ",
        );
        builder.push_values(chunk, |mut tuple, row| {
            tuple
                .push_bind(row.chat_id)
                .push_bind(row.msg_id)
                .push_bind(&row.url_hash)
                .push_bind(to_db(row.date))
                .push_bind(row.internal.map(|link| link.0))
                .push_bind(row.internal.map(|link| link.1));
        });
        builder.push(
            " ON CONFLICT (chat_id, msg_id, url_hash) DO UPDATE SET
                date = EXCLUDED.date,
                internal_chat_id = EXCLUDED.internal_chat_id,
                internal_msg_id = EXCLUDED.internal_msg_id",
        );
        builder.build().execute(&mut *conn).await?;
    }
    Ok(())
}

/// Hashes whose page was fetched and has not expired: no need to ask the linker again.
pub(crate) async fn fresh_hashes(
    conn: &mut PgConnection,
    hashes: Vec<String>,
) -> Result<HashSet<String>> {
    if hashes.is_empty() {
        return Ok(HashSet::new());
    }
    let rows: Vec<(String,)> =
        sqlx::query_as("SELECT url_hash FROM links WHERE url_hash = ANY($1) AND expires_at > now()")
            .bind(hashes)
            .fetch_all(&mut *conn)
            .await?;
    Ok(rows.into_iter().map(|(hash,)| hash).collect())
}

/// Stores a fetched page (the linker has no database). An older result never replaces a
/// newer one; the summary the agent generated later is never touched.
pub(crate) async fn upsert_link(pool: &PgPool, link: &LinkResult) -> Result<()> {
    let expires = link
        .fetched_at
        .checked_add(Span::new().hours(LINK_TTL_DAYS * 24))
        .unwrap_or(link.fetched_at);
    sqlx::query(
        "INSERT INTO links (url_hash, url, final_url, domain, status, content_type, title, text,
                            lang, extractor, fetched_at, expires_at, error)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13)
         ON CONFLICT (url_hash) DO UPDATE SET
            url = EXCLUDED.url, final_url = EXCLUDED.final_url, domain = EXCLUDED.domain,
            status = EXCLUDED.status, content_type = EXCLUDED.content_type,
            title = EXCLUDED.title, text = EXCLUDED.text, lang = EXCLUDED.lang,
            extractor = EXCLUDED.extractor, fetched_at = EXCLUDED.fetched_at,
            expires_at = EXCLUDED.expires_at, error = EXCLUDED.error
         WHERE links.fetched_at IS NULL OR links.fetched_at <= EXCLUDED.fetched_at",
    )
    .bind(&link.url_hash)
    .bind(strip_nul(&link.url))
    .bind(link.final_url.as_deref().map(strip_nul))
    .bind(strip_nul(&link.domain))
    .bind(&link.status)
    .bind(link.content_type.as_deref().map(strip_nul))
    .bind(link.title.as_deref().map(strip_nul))
    .bind(link.text.as_deref().map(strip_nul))
    .bind(&link.lang)
    .bind(&link.extractor)
    .bind(to_db(link.fetched_at))
    .bind(to_db(expires))
    .bind(link.error.as_deref().map(strip_nul))
    .execute(pool)
    .await?;
    Ok(())
}

fn strip_nul(text: &str) -> String {
    text.replace('\0', "")
}

pub(crate) async fn set_internal(
    pool: &PgPool,
    url_hash: &str,
    chat_id: i64,
    msg_id: i64,
) -> Result<()> {
    sqlx::query(
        "UPDATE message_links SET internal_chat_id = $2, internal_msg_id = $3 WHERE url_hash = $1",
    )
    .bind(url_hash)
    .bind(chat_id)
    .bind(msg_id)
    .execute(pool)
    .await?;
    Ok(())
}

pub(crate) async fn messages_with_link(pool: &PgPool, url_hash: &str) -> Result<Vec<(i64, i64)>> {
    Ok(
        sqlx::query_as("SELECT chat_id, msg_id FROM message_links WHERE url_hash = $1")
            .bind(url_hash)
            .fetch_all(pool)
            .await?,
    )
}

use jiff::Timestamp;
use serde::Deserialize;
use serde_json::Value;
use server_common::api::{DigestItemView, DigestView};
use server_common::events::DigestStatus;
use server_db::{PgPool, Result, from_db, opt_from_db, to_db};
use sqlx::FromRow;

use super::markdown::title_of;
use crate::failure::ApiFailure;

const COLUMNS: &str = "id, period_from, period_to, target_chat, status, content_md, items, model, \
     created_at, decided_at, publish_at, published_ids, telegraph_url";

#[derive(Debug, Clone, FromRow)]
pub(crate) struct DigestRow {
    pub(crate) id: i64,
    pub(crate) period_from: jiff_sqlx::Timestamp,
    pub(crate) period_to: jiff_sqlx::Timestamp,
    pub(crate) target_chat: String,
    pub(crate) status: String,
    pub(crate) content_md: Option<String>,
    pub(crate) items: Value,
    pub(crate) model: Option<String>,
    pub(crate) created_at: jiff_sqlx::Timestamp,
    pub(crate) decided_at: Option<jiff_sqlx::Timestamp>,
    pub(crate) publish_at: Option<jiff_sqlx::Timestamp>,
    pub(crate) published_ids: Vec<i64>,
    pub(crate) telegraph_url: Option<String>,
}

/// An item as the digest builder stored it; every field but the number may be missing.
#[derive(Debug, Deserialize)]
struct StoredItem {
    no: u32,
    #[serde(default)]
    rubric: String,
    #[serde(default)]
    title: String,
    #[serde(default)]
    body: String,
    #[serde(default)]
    links: Vec<String>,
    #[serde(default)]
    score: f64,
    #[serde(default)]
    removed: bool,
}

impl DigestRow {
    pub(crate) fn status(&self) -> Option<DigestStatus> {
        serde_json::from_value(Value::String(self.status.clone())).ok()
    }

    pub(crate) fn period(&self) -> (Timestamp, Timestamp) {
        (from_db(self.period_from), from_db(self.period_to))
    }

    pub(crate) fn publish_at(&self) -> Option<Timestamp> {
        opt_from_db(self.publish_at)
    }

    pub(crate) fn items(&self) -> Vec<DigestItemView> {
        let Some(array) = self.items.as_array() else {
            return Vec::new();
        };
        array
            .iter()
            .filter_map(
                |value| match serde_json::from_value::<StoredItem>(value.clone()) {
                    Ok(item) => Some(DigestItemView {
                        no: item.no,
                        rubric: item.rubric,
                        title: item.title,
                        body: item.body,
                        links: item.links,
                        score: item.score,
                        removed: item.removed,
                    }),
                    Err(_) => {
                        tracing::warn!(
                            digest_id = self.id,
                            "a stored digest item could not be read"
                        );
                        None
                    }
                },
            )
            .collect()
    }

    pub(crate) fn view(&self) -> Result<DigestView, ApiFailure> {
        let status = self.status().ok_or_else(|| {
            ApiFailure::internal(format!("digest {} has an unknown status", self.id))
        })?;
        let (period_from, period_to) = self.period();
        Ok(DigestView {
            id: self.id,
            status,
            target: self.target_chat.clone(),
            period_from,
            period_to,
            content_md: self.content_md.clone(),
            items: self.items(),
            model: self.model.clone(),
            created_at: from_db(self.created_at),
            decided_at: opt_from_db(self.decided_at),
            publish_at: self.publish_at(),
            published_ids: self.published_ids.clone(),
            telegraph_url: self.telegraph_url.clone(),
            title: self.content_md.as_deref().and_then(title_of),
        })
    }
}

pub(crate) async fn get(pool: &PgPool, id: i64) -> Result<Option<DigestRow>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} FROM digests WHERE id = $1"
    )))
    .bind(id)
    .fetch_optional(pool)
    .await?)
}

pub(crate) async fn list(
    pool: &PgPool,
    status: Option<&str>,
    limit: i64,
) -> Result<Vec<DigestRow>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} FROM digests WHERE ($1::text IS NULL OR status = $1) ORDER BY created_at DESC LIMIT $2"
    )))
    .bind(status)
    .bind(limit)
    .fetch_all(pool)
    .await?)
}

/// Draft or approved to approved. `publish_now` stamps `publish_at` with the present moment.
pub(crate) async fn approve(
    pool: &PgPool,
    id: i64,
    actor: &str,
    publish_now: bool,
) -> Result<Option<DigestRow>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "UPDATE digests SET status = 'approved', decided_at = COALESCE(decided_at, now()), decided_by = $2,
            publish_at = CASE WHEN $3 THEN now() ELSE publish_at END
         WHERE id = $1 AND status IN ('draft', 'approved') RETURNING {COLUMNS}"
    )))
    .bind(id)
    .bind(actor)
    .bind(publish_now)
    .fetch_optional(pool)
    .await?)
}

/// The auto-publish loop's claim: only a draft, so a rejection that landed first wins.
pub(crate) async fn approve_draft(
    pool: &PgPool,
    id: i64,
    actor: &str,
) -> Result<Option<DigestRow>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "UPDATE digests SET status = 'approved', decided_at = now(), decided_by = $2
         WHERE id = $1 AND status = 'draft' RETURNING {COLUMNS}"
    )))
    .bind(id)
    .bind(actor)
    .fetch_optional(pool)
    .await?)
}

pub(crate) async fn reject(pool: &PgPool, id: i64, actor: &str) -> Result<Option<DigestRow>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "UPDATE digests SET status = 'rejected', decided_at = now(), decided_by = $2, publish_at = NULL
         WHERE id = $1 AND status IN ('draft', 'approved') RETURNING {COLUMNS}"
    )))
    .bind(id)
    .bind(actor)
    .fetch_optional(pool)
    .await?)
}

pub(crate) async fn mark_published(
    pool: &PgPool,
    id: i64,
    message_ids: &[i64],
    telegraph_url: Option<&str>,
) -> Result<Option<DigestRow>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "UPDATE digests SET status = 'published', published_ids = $2, telegraph_url = $3, error = NULL
         WHERE id = $1 AND status IN ('approved', 'published') RETURNING {COLUMNS}"
    )))
    .bind(id)
    .bind(message_ids)
    .bind(telegraph_url)
    .fetch_optional(pool)
    .await?)
}

pub(crate) async fn replace_content(
    pool: &PgPool,
    id: i64,
    items: &Value,
    content_md: &str,
) -> Result<Option<DigestRow>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "UPDATE digests SET items = $2, content_md = $3 WHERE id = $1 AND status = 'draft' RETURNING {COLUMNS}"
    )))
    .bind(id)
    .bind(items)
    .bind(content_md)
    .fetch_optional(pool)
    .await?)
}

pub(crate) async fn schedule_auto_publish(pool: &PgPool, id: i64, hours: u32) -> Result<bool> {
    let done = sqlx::query(
        "UPDATE digests SET publish_at = now() + make_interval(hours => $2)
         WHERE id = $1 AND status = 'draft' AND publish_at IS NULL",
    )
    .bind(id)
    .bind(i32::try_from(hours).unwrap_or(i32::MAX))
    .execute(pool)
    .await?;
    Ok(done.rows_affected() == 1)
}

pub(crate) async fn clear_auto_publish(pool: &PgPool) -> Result<u64> {
    let done = sqlx::query(
        "UPDATE digests SET publish_at = NULL WHERE status = 'draft' AND publish_at IS NOT NULL",
    )
    .execute(pool)
    .await?;
    Ok(done.rows_affected())
}

pub(crate) async fn auto_due(pool: &PgPool, now: Timestamp) -> Result<Vec<i64>> {
    let rows: Vec<(i64,)> = sqlx::query_as(
        "SELECT id FROM digests WHERE status = 'draft' AND publish_at IS NOT NULL AND publish_at <= $1
         ORDER BY publish_at LIMIT 20",
    )
    .bind(to_db(now))
    .fetch_all(pool)
    .await?;
    Ok(rows.into_iter().map(|(id,)| id).collect())
}

pub(crate) async fn upsert_feedback(
    pool: &PgPool,
    id: i64,
    item_no: i32,
    verdict: &str,
    actor: &str,
) -> Result<()> {
    sqlx::query(
        "INSERT INTO digest_feedback (digest_id, item_no, verdict, actor) VALUES ($1, $2, $3, $4)
         ON CONFLICT (digest_id, item_no, actor) DO UPDATE SET verdict = EXCLUDED.verdict, at = now()",
    )
    .bind(id)
    .bind(item_no)
    .bind(verdict)
    .bind(actor)
    .execute(pool)
    .await?;
    Ok(())
}

#[cfg(test)]
mod tests;

use jiff::Timestamp;
use knowledge_core::hot::Features;
use serde::{Deserialize, Serialize};
use server_common::api::DigestItemView;
use server_common::events::DigestBuildJob;
use sqlx::PgPool;

use crate::error::{DigestError, Result};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct StoredMember {
    pub chat_id: i64,
    pub msg_id: i64,
}

/// An item as stored in `digests.items`: the view the API shows plus what a rewrite and the
/// weight fit need. `no` and `features` are read by analytics' fit.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct StoredItem {
    #[serde(flatten)]
    pub view: DigestItemView,
    pub item_type: String,
    pub item_id: String,
    pub features: Features,
    pub chat_ids: Vec<i64>,
    pub members: Vec<StoredMember>,
}

#[derive(Debug, sqlx::FromRow)]
pub(crate) struct DigestRow {
    pub period_from: jiff_sqlx::Timestamp,
    pub period_to: jiff_sqlx::Timestamp,
    pub target_chat: String,
    pub status: String,
    pub content_md: Option<String>,
    pub items: serde_json::Value,
}

impl DigestRow {
    pub(crate) fn period(&self) -> (Timestamp, Timestamp) {
        (self.period_from.to_jiff(), self.period_to.to_jiff())
    }

    pub(crate) fn stored_items(&self) -> Result<Vec<StoredItem>> {
        serde_json::from_value(self.items.clone())
            .map_err(|error| DigestError::Corrupt(error.to_string()))
    }

    /// The overall title: the first heading of the rendered text.
    pub(crate) fn title(&self) -> Option<String> {
        self.content_md
            .as_deref()?
            .lines()
            .next()?
            .strip_prefix("# ")
            .map(|title| title.trim().to_string())
            .filter(|title| !title.is_empty())
    }
}

pub(crate) async fn insert_building(
    pool: &PgPool,
    job: &DigestBuildJob,
    target: &str,
) -> Result<i64> {
    let (id,): (i64,) = sqlx::query_as(
        "INSERT INTO digests (period_from, period_to, target_chat, status, schedule, requested_by)
         VALUES ($1, $2, $3, 'building', $4, $5) RETURNING id",
    )
    .bind(server_db::to_db(job.period_from))
    .bind(server_db::to_db(job.period_to))
    .bind(target)
    .bind(&job.schedule)
    .bind(&job.requested_by)
    .fetch_one(pool)
    .await?;
    Ok(id)
}

pub(crate) async fn finish_build(
    pool: &PgPool,
    id: i64,
    content_md: &str,
    items: &[StoredItem],
    model: &str,
) -> Result<()> {
    let items =
        serde_json::to_value(items).map_err(|error| DigestError::Corrupt(error.to_string()))?;
    sqlx::query("UPDATE digests SET status = 'draft', content_md = $2, items = $3, model = $4, error = NULL WHERE id = $1")
        .bind(id)
        .bind(content_md)
        .bind(items)
        .bind(model)
        .execute(pool)
        .await?;
    Ok(())
}

pub(crate) async fn fail(pool: &PgPool, id: i64, error: &str) -> Result<()> {
    sqlx::query("UPDATE digests SET status = 'failed', error = $2 WHERE id = $1")
        .bind(id)
        .bind(error.chars().take(500).collect::<String>())
        .execute(pool)
        .await?;
    Ok(())
}

pub(crate) async fn load(pool: &PgPool, id: i64) -> Result<DigestRow> {
    sqlx::query_as("SELECT id, period_from, period_to, target_chat, status, content_md, items FROM digests WHERE id = $1")
        .bind(id)
        .fetch_optional(pool)
        .await?
        .ok_or(DigestError::NotFound(id))
}

/// A rewritten digest is a draft again: a pending auto-publication is cancelled.
pub(crate) async fn finish_rewrite(
    pool: &PgPool,
    id: i64,
    content_md: &str,
    items: &[StoredItem],
    model: &str,
) -> Result<()> {
    let items =
        serde_json::to_value(items).map_err(|error| DigestError::Corrupt(error.to_string()))?;
    sqlx::query(
        "UPDATE digests SET status = 'draft', publish_at = NULL, decided_at = NULL, content_md = $2, items = $3, model = $4
         WHERE id = $1 AND status IN ('draft', 'approved')",
    )
    .bind(id)
    .bind(content_md)
    .bind(items)
    .bind(model)
    .execute(pool)
    .await?;
    Ok(())
}

#[cfg(test)]
mod tests;

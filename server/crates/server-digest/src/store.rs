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

/// What a build finds when it starts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Started {
    /// The row is this build's to fill: new, or left unfinished by an earlier delivery.
    Building(i64),
    /// An earlier delivery wrote the draft; it may have died before announcing it.
    Drafted(i64),
    /// The owner has already decided on it.
    Decided(i64),
}

/// `job_id` is the event id of the job. The unfinished row of the same job is taken over; one
/// that has a text is never touched.
pub(crate) async fn start_build(
    pool: &PgPool,
    job: &DigestBuildJob,
    target: &str,
    job_id: &str,
) -> Result<Started> {
    let taken: Option<(i64,)> = sqlx::query_as(
        "INSERT INTO digests (period_from, period_to, target_chat, status, schedule, requested_by, job_id)
         VALUES ($1, $2, $3, 'building', $4, $5, $6)
         ON CONFLICT (job_id) DO UPDATE SET status = 'building', error = NULL
         WHERE digests.status IN ('building', 'failed')
         RETURNING id",
    )
    .bind(server_db::to_db(job.period_from))
    .bind(server_db::to_db(job.period_to))
    .bind(target)
    .bind(&job.schedule)
    .bind(&job.requested_by)
    .bind(job_id)
    .fetch_optional(pool)
    .await?;
    if let Some((id,)) = taken {
        return Ok(Started::Building(id));
    }
    let (id, status): (i64, String) =
        sqlx::query_as("SELECT id, status FROM digests WHERE job_id = $1")
            .bind(job_id)
            .fetch_one(pool)
            .await?;
    Ok(if status == "draft" {
        Started::Drafted(id)
    } else {
        Started::Decided(id)
    })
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

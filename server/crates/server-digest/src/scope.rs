use server_common::events::DigestBuildJob;
use sqlx::PgPool;

use crate::error::{DigestError, Result};

/// The job's chats and the chats carrying any of its tags; with neither given, every
/// enabled chat. A disabled chat is never read.
pub async fn resolve(pool: &PgPool, job: &DigestBuildJob) -> Result<Vec<i64>> {
    let rows: Vec<(i64,)> = if job.chat_ids.is_empty() && job.chat_tags.is_empty() {
        sqlx::query_as("SELECT chat_id FROM chats WHERE enabled ORDER BY chat_id")
            .fetch_all(pool)
            .await?
    } else {
        sqlx::query_as("SELECT chat_id FROM chats WHERE enabled AND (chat_id = ANY($1) OR tags && $2) ORDER BY chat_id")
            .bind(&job.chat_ids)
            .bind(&job.chat_tags)
            .fetch_all(pool)
            .await?
    };
    let ids: Vec<i64> = rows.into_iter().map(|(id,)| id).collect();
    if ids.is_empty() {
        return Err(DigestError::Invalid(
            "the scope matches no enabled chat".to_string(),
        ));
    }
    Ok(ids)
}

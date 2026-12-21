use server_common::events::DigestBuildJob;
use sqlx::PgPool;

use crate::error::{DigestError, Result};

/// The job's chats and the chats carrying any of its tags; with neither given, every
/// enabled chat. A disabled chat is never read.
pub async fn resolve(pool: &PgPool, job: &DigestBuildJob) -> Result<Vec<i64>> {
    Ok(resolve_for(pool, job, false).await?.chat_ids)
}

/// The chats a digest reads, and how many `local_only` ones were left out of them (with
/// `public_only`, which a machine without a local model needs: such a chat never reaches a
/// model, so it is not even loaded). The scope may then be empty while chats were left out.
pub async fn resolve_for(
    pool: &PgPool,
    job: &DigestBuildJob,
    public_only: bool,
) -> Result<Resolved> {
    let rows: Vec<(i64, bool)> = if job.chat_ids.is_empty() && job.chat_tags.is_empty() {
        sqlx::query_as("SELECT chat_id, local_only FROM chats WHERE enabled ORDER BY chat_id")
            .fetch_all(pool)
            .await?
    } else {
        sqlx::query_as("SELECT chat_id, local_only FROM chats WHERE enabled AND (chat_id = ANY($1) OR tags && $2) ORDER BY chat_id")
            .bind(&job.chat_ids)
            .bind(&job.chat_tags)
            .fetch_all(pool)
            .await?
    };
    if rows.is_empty() {
        return Err(DigestError::Invalid(
            "the scope matches no enabled chat".to_string(),
        ));
    }
    let private_left_out = rows
        .iter()
        .filter(|(_, local_only)| public_only && *local_only)
        .count();
    let chat_ids = rows
        .into_iter()
        .filter(|(_, local_only)| !(public_only && *local_only))
        .map(|(id, _)| id)
        .collect();
    Ok(Resolved {
        chat_ids,
        private_left_out,
    })
}

pub struct Resolved {
    pub chat_ids: Vec<i64>,
    pub private_left_out: usize,
}

//! `failed_jobs`: what the bus consumer set aside after its last attempt (spec §5.4).

use async_trait::async_trait;
use sqlx::PgPool;

use crate::Result;

pub struct PgFailedJobs(pub PgPool);

#[async_trait]
impl server_common::bus::FailedJobSink for PgFailedJobs {
    async fn record(
        &self,
        stream: &str,
        subject: &str,
        payload: &[u8],
        error: &str,
        attempts: i64,
    ) {
        if let Err(write_error) = insert(&self.0, stream, subject, payload, error, attempts).await {
            tracing::error!(%subject, %write_error, "could not record a failed job");
        }
    }
}

pub async fn insert(
    pool: &PgPool,
    stream: &str,
    subject: &str,
    payload: &[u8],
    error: &str,
    attempts: i64,
) -> Result<()> {
    let payload: Option<serde_json::Value> = serde_json::from_slice(payload).ok();
    sqlx::query(
        "INSERT INTO failed_jobs (stream, subject, payload, error, attempts) VALUES ($1, $2, $3, $4, $5)",
    )
    .bind(stream)
    .bind(subject)
    .bind(payload)
    .bind(truncate(error, 2000))
    .bind(i32::try_from(attempts).unwrap_or(i32::MAX))
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn count_since(pool: &PgPool, hours: i32) -> Result<i64> {
    let (count,): (i64,) = sqlx::query_as(
        "SELECT count(*) FROM failed_jobs WHERE at > now() - make_interval(hours => $1)",
    )
    .bind(hours)
    .fetch_one(pool)
    .await?;
    Ok(count)
}

fn truncate(text: &str, max_chars: usize) -> String {
    text.chars().take(max_chars).collect()
}

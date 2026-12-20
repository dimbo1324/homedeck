//! `event_dedup`: for a consumer whose effect is not an upsert (an alert sent, a counter
//! incremented), the event ids it already handled.

use sqlx::PgPool;

use crate::Result;

/// Records the event; `false` when it was already recorded (a redelivery).
pub async fn first_time(pool: &PgPool, consumer: &str, event_id: &str) -> Result<bool> {
    let inserted = sqlx::query(
        "INSERT INTO event_dedup (consumer, event_id) VALUES ($1, $2) ON CONFLICT DO NOTHING",
    )
    .bind(consumer)
    .bind(event_id)
    .execute(pool)
    .await?
    .rows_affected();
    Ok(inserted == 1)
}

/// Forgets a handled event, when the work it guarded failed after the mark was written.
pub async fn forget(pool: &PgPool, consumer: &str, event_id: &str) -> Result<()> {
    sqlx::query("DELETE FROM event_dedup WHERE consumer = $1 AND event_id = $2")
        .bind(consumer)
        .bind(event_id)
        .execute(pool)
        .await?;
    Ok(())
}

/// Drops marks older than the longest stream retention (90 days): nothing older can come again.
pub async fn prune(pool: &PgPool) -> Result<u64> {
    Ok(
        sqlx::query("DELETE FROM event_dedup WHERE at < now() - interval '90 days'")
            .execute(pool)
            .await?
            .rows_affected(),
    )
}

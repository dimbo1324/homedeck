//! `settings`: small runtime values the owner changes from the bot (digest mode, targets),
//! layered over `server.toml`. A key here wins over the file until it is deleted.

use serde::Serialize;
use serde::de::DeserializeOwned;
use sqlx::PgPool;

use crate::Result;

pub mod keys {
    pub const DIGEST_MODE: &str = "digest.mode";
    pub const DIGEST_AUTO_HOURS: &str = "digest.auto_publish_after_hours";
    pub const DIGEST_DEFAULT_TARGET: &str = "digest.default_target";
    pub const RELEVANCE_THRESHOLD: &str = "relevance.threshold";
    /// The hot-score weights fitted from feedback (stage 5), overriding `[hot.weights]`.
    pub const HOT_WEIGHTS_FITTED: &str = "hot.weights.fitted";
    pub const CONTROL_API_STARTED_AT: &str = "control_api.started_at";
    /// The instant up to which the container logs are archived; moved only after an archive is written.
    /// What the spending watch has already told the owner today (`spending_watch::Memory`).
    pub const SPENDING_WATCH_STATE: &str = "spending.watch.state";
    pub const LOG_ARCHIVE_UNTIL: &str = "backup.log_archive_until";
}

pub async fn get<T: DeserializeOwned>(pool: &PgPool, key: &str) -> Result<Option<T>> {
    let row: Option<(serde_json::Value,)> =
        sqlx::query_as("SELECT value FROM settings WHERE key = $1")
            .bind(key)
            .fetch_optional(pool)
            .await?;
    Ok(row.and_then(|(value,)| serde_json::from_value(value).ok()))
}

pub async fn set<T: Serialize>(pool: &PgPool, key: &str, value: &T) -> Result<()> {
    set_in(pool, key, value).await
}

/// [`set`] on any executor: a transaction's connection makes the write part of it.
pub async fn set_in<'e, E, T>(executor: E, key: &str, value: &T) -> Result<()>
where
    E: sqlx::PgExecutor<'e>,
    T: Serialize,
{
    let value =
        serde_json::to_value(value).map_err(|error| crate::DbError::Invalid(error.to_string()))?;
    sqlx::query(
        "INSERT INTO settings (key, value) VALUES ($1, $2)
         ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value, updated_at = now()",
    )
    .bind(key)
    .bind(value)
    .execute(executor)
    .await?;
    Ok(())
}

pub async fn delete(pool: &PgPool, key: &str) -> Result<()> {
    sqlx::query("DELETE FROM settings WHERE key = $1")
        .bind(key)
        .execute(pool)
        .await?;
    Ok(())
}

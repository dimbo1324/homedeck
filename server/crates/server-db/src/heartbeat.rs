//! `heartbeat`: one row per service, its last beat (spec F-SCH-2).

use async_trait::async_trait;
use jiff::Timestamp;
use sqlx::PgPool;

use crate::{Result, from_db, to_db};

pub struct PgHeartbeat {
    pub pool: PgPool,
    pub version: String,
}

#[async_trait]
impl server_common::heartbeat::HeartbeatSink for PgHeartbeat {
    async fn beat(&self, service: &str) -> server_common::Result<()> {
        record(&self.pool, service, Timestamp::now(), &self.version)
            .await
            .map_err(Into::into)
    }
}

pub async fn record(pool: &PgPool, service: &str, at: Timestamp, version: &str) -> Result<()> {
    sqlx::query(
        "INSERT INTO heartbeat (service, at, version) VALUES ($1, $2, $3)
         ON CONFLICT (service) DO UPDATE SET at = GREATEST(heartbeat.at, EXCLUDED.at), version = EXCLUDED.version",
    )
    .bind(service)
    .bind(to_db(at))
    .bind(version)
    .execute(pool)
    .await?;
    Ok(())
}

#[derive(Debug, Clone)]
pub struct Beat {
    pub service: String,
    pub at: Timestamp,
    pub version: Option<String>,
}

pub async fn all(pool: &PgPool) -> Result<Vec<Beat>> {
    let rows: Vec<(String, jiff_sqlx::Timestamp, Option<String>)> =
        sqlx::query_as("SELECT service, at, version FROM heartbeat ORDER BY service")
            .fetch_all(pool)
            .await?;
    Ok(rows
        .into_iter()
        .map(|(service, at, version)| Beat {
            service,
            at: from_db(at),
            version,
        })
        .collect())
}

/// The newest heartbeat of any service: when the system was last known to be running.
pub async fn latest(pool: &PgPool) -> Result<Option<Timestamp>> {
    let row: Option<(Option<jiff_sqlx::Timestamp>,)> =
        sqlx::query_as("SELECT max(at) FROM heartbeat")
            .fetch_optional(pool)
            .await?;
    Ok(row.and_then(|(at,)| at).map(from_db))
}

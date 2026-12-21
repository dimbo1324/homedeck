//! The HomeDeck Server database: migrations, the pool, and the repositories more than one
//! service needs. A query only one service runs lives in that service.
//!
//! Conventions every service follows:
//! - **Runtime queries** (`sqlx::query`, `query_as` with `#[derive(FromRow)]`), never the
//!   `query!` macros: a build needs neither a live database nor offline query data.
//! - **Time** is `timestamptz`, bound and read through `jiff_sqlx::Timestamp`; convert with
//!   [`to_db`] and [`from_db`].
//! - **Vectors** are `halfvec(1024)`, bound as `pgvector::HalfVector` (see [`vector`]).
//! - **Idempotency**: writes are upserts on natural keys; a consumer that cannot be made so
//!   records the event id in `event_dedup` ([`dedup`]).

pub mod audit;
pub mod chats;
pub mod dedup;
pub mod error;
pub mod failed_jobs;
pub mod heartbeat;
pub mod partitions;
pub mod retention;
pub mod settings;
pub mod spending;
pub mod vector;

use std::time::Duration;

pub use error::{DbError, Result};
use server_common::env::PostgresEnv;
use server_common::logging::{note, observe};
use server_common::process;
pub use sqlx::PgPool;
use sqlx::postgres::PgPoolOptions;

pub static MIGRATOR: sqlx::migrate::Migrator = sqlx::migrate!("./migrations");

/// Opens the pool, waiting for Postgres to accept connections (at boot it may start after
/// the service).
pub async fn connect(env: &PostgresEnv, application: &str) -> Result<PgPool> {
    let span = process!("db.connect", host = %env.host, database = %env.database, application);
    observe(span, open(env, application)).await
}

async fn open(env: &PostgresEnv, application: &str) -> Result<PgPool> {
    let url = env.url();
    let options: sqlx::postgres::PgConnectOptions = url
        .expose()
        .parse::<sqlx::postgres::PgConnectOptions>()
        .map_err(|error| DbError::Config(error.to_string()))?
        .application_name(application);
    let mut delay = Duration::from_secs(1);
    let mut attempts = 0_u32;
    loop {
        attempts += 1;
        match PgPoolOptions::new()
            .max_connections(env.max_connections)
            .acquire_timeout(Duration::from_secs(10))
            .connect_with(options.clone())
            .await
        {
            Ok(pool) => {
                note("attempts", attempts);
                return Ok(pool);
            }
            Err(error) if delay <= Duration::from_secs(30) => {
                tracing::warn!(%error, retry_in_s = delay.as_secs(), "Postgres not ready");
                tokio::time::sleep(delay).await;
                delay *= 2;
            }
            Err(error) => return Err(DbError::Sqlx(error)),
        }
    }
}

/// Applies pending migrations. Run by the control API at start (one migrator, no race);
/// the other services wait for its `/readyz` through the compose dependency.
pub async fn migrate(pool: &PgPool) -> Result<()> {
    observe(process!("db.migrate"), async {
        MIGRATOR.run(pool).await?;
        Ok(())
    })
    .await
}

pub fn to_db(at: jiff::Timestamp) -> jiff_sqlx::Timestamp {
    jiff_sqlx::Timestamp::from(at)
}

pub fn from_db(at: jiff_sqlx::Timestamp) -> jiff::Timestamp {
    at.to_jiff()
}

pub fn opt_from_db(at: Option<jiff_sqlx::Timestamp>) -> Option<jiff::Timestamp> {
    at.map(from_db)
}

/// The readiness check for `/readyz`.
pub struct PgReady(pub PgPool);

#[async_trait::async_trait]
impl server_common::health::ReadinessCheck for PgReady {
    fn name(&self) -> &'static str {
        "postgres"
    }
    async fn check(&self) -> std::result::Result<(), String> {
        sqlx::query("SELECT 1")
            .execute(&self.0)
            .await
            .map(|_| ())
            .map_err(|error| error.to_string())
    }
}

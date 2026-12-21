//! A scratch database on the server being checked: created for one restore, dropped whatever
//! happens to it.

use server_common::env::PostgresEnv;
use sqlx::postgres::PgConnectOptions;
use sqlx::{Connection, PgConnection, PgPool};
use tokio::io::BufReader;

use crate::backup::error::BackupError;
use crate::backup::snapshot::quote;

pub(crate) const PREFIX: &str = "hd_check_";

pub(crate) struct Throwaway {
    pool: PgPool,
    name: String,
    dropped: bool,
}

impl Throwaway {
    pub(crate) async fn create(pool: &PgPool, name: String) -> Result<Self, BackupError> {
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "CREATE DATABASE {}",
            quote(&name)
        )))
        .execute(pool)
        .await?;
        Ok(Self {
            pool: pool.clone(),
            name,
            dropped: false,
        })
    }

    pub(crate) fn name(&self) -> &str {
        &self.name
    }

    pub(crate) async fn connect(
        &self,
        postgres: &PostgresEnv,
    ) -> Result<PgConnection, BackupError> {
        let mut target = postgres.clone();
        target.database.clone_from(&self.name);
        let options: PgConnectOptions = target
            .url()
            .expose()
            .parse()
            .map_err(|error: sqlx::Error| BackupError::Db(error))?;
        Ok(PgConnection::connect_with(&options).await?)
    }

    pub(crate) async fn drop_now(mut self) -> Result<(), BackupError> {
        self.dropped = true;
        drop_database(&self.pool, &self.name).await
    }
}

impl Drop for Throwaway {
    fn drop(&mut self) {
        if self.dropped {
            return;
        }
        let (pool, name) = (self.pool.clone(), self.name.clone());
        if let Ok(runtime) = tokio::runtime::Handle::try_current() {
            runtime.spawn(async move {
                if let Err(error) = drop_database(&pool, &name).await {
                    tracing::warn!(%error, "could not drop a throwaway database");
                }
            });
        }
    }
}

async fn drop_database(pool: &PgPool, name: &str) -> Result<(), BackupError> {
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "DROP DATABASE IF EXISTS {} WITH (FORCE)",
        quote(name)
    )))
    .execute(pool)
    .await?;
    Ok(())
}

/// Drops what an earlier, interrupted check left behind.
pub(crate) async fn sweep(pool: &PgPool) -> Result<usize, BackupError> {
    let names: Vec<(String,)> =
        sqlx::query_as("SELECT datname::text FROM pg_database WHERE datname LIKE 'hd\\_check\\_%'")
            .fetch_all(pool)
            .await?;
    for (name,) in &names {
        drop_database(pool, name).await?;
    }
    Ok(names.len())
}

/// Loads a `copy` piece with its own statement.
pub(crate) async fn load_copy(
    connection: &mut PgConnection,
    statement: &str,
    file: &std::path::Path,
) -> Result<u64, BackupError> {
    let mut copy = connection.copy_in_raw(statement).await?;
    let input = tokio::fs::File::open(file).await?;
    copy.read_from(BufReader::new(input)).await?;
    Ok(copy.finish().await?)
}

pub(crate) async fn count(connection: &mut PgConnection, table: &str) -> Result<u64, sqlx::Error> {
    let quoted = table.split_once('.').map_or_else(
        || quote(table),
        |(schema, name)| format!("{}.{}", quote(schema), quote(name)),
    );
    let (rows,): (i64,) = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT count(*) FROM {quoted}"
    )))
    .fetch_one(connection)
    .await?;
    Ok(u64::try_from(rows).unwrap_or(0))
}

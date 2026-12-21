//! One exported snapshot, held for the whole backup. Every `pg_dump` of the backup is given
//! its id, and the row counts and the `COPY` pieces are read inside the same transaction, so
//! the pieces describe one instant of the database even while rows are being written.

use futures::TryStreamExt;
use sqlx::{PgPool, Postgres, Transaction};
use tokio::io::{AsyncWriteExt, BufWriter};
use tokio_util::sync::CancellationToken;

use super::error::BackupError;

pub(crate) const BLOCK_BYTES: u64 = 8192;

#[derive(Debug, Clone)]
pub(crate) struct TableInfo {
    pub(crate) schema: String,
    pub(crate) name: String,
    /// Heap and TOAST, without indexes.
    pub(crate) bytes: u64,
}

pub(crate) fn quote(identifier: &str) -> String {
    format!("\"{}\"", identifier.replace('"', "\"\""))
}

impl TableInfo {
    pub(crate) fn qualified(&self) -> String {
        format!("{}.{}", self.schema, self.name)
    }

    pub(crate) fn quoted(&self) -> String {
        format!("{}.{}", quote(&self.schema), quote(&self.name))
    }
}

/// Heap blocks `from..to` of a table, `to` open when `None`, and the columns to carry.
pub(crate) struct BlockRange<'a> {
    pub(crate) table: &'a TableInfo,
    pub(crate) columns: &'a [String],
    pub(crate) from: u64,
    pub(crate) to: Option<u64>,
}

pub(crate) enum CopyOutcome {
    Done { bytes: u64, rows: u64 },
    TooLarge,
}

pub(crate) struct Snapshot {
    tx: Transaction<'static, Postgres>,
    id: String,
}

impl Snapshot {
    pub(crate) async fn open(pool: &PgPool) -> Result<Self, BackupError> {
        let mut tx = pool.begin().await?;
        sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ, READ ONLY")
            .execute(&mut *tx)
            .await?;
        let (id,): (String,) = sqlx::query_as("SELECT pg_export_snapshot()")
            .fetch_one(&mut *tx)
            .await?;
        Ok(Self { tx, id })
    }

    pub(crate) fn id(&self) -> &str {
        &self.id
    }

    pub(crate) async fn close(self) -> Result<(), BackupError> {
        self.tx.rollback().await?;
        Ok(())
    }

    pub(crate) async fn tables(&mut self) -> Result<Vec<TableInfo>, BackupError> {
        let rows: Vec<(String, String, i64)> = sqlx::query_as(
            "SELECT n.nspname::text, c.relname::text, pg_table_size(c.oid)
             FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace
             WHERE c.relkind = 'r'
               AND n.nspname <> 'information_schema'
               AND n.nspname NOT LIKE 'pg\\_%'
               AND NOT EXISTS (
                   SELECT 1 FROM pg_depend d
                   WHERE d.classid = 'pg_class'::regclass AND d.objid = c.oid AND d.deptype = 'e')
             ORDER BY 1, 2",
        )
        .fetch_all(&mut *self.tx)
        .await?;
        Ok(rows
            .into_iter()
            .map(|(schema, name, bytes)| TableInfo {
                schema,
                name,
                bytes: u64::try_from(bytes).unwrap_or(0),
            })
            .collect())
    }

    pub(crate) async fn sequences(&mut self) -> Result<Vec<String>, BackupError> {
        let rows: Vec<(String, String)> = sqlx::query_as(
            "SELECT n.nspname::text, c.relname::text
             FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace
             WHERE c.relkind = 'S'
               AND n.nspname <> 'information_schema'
               AND n.nspname NOT LIKE 'pg\\_%'
             ORDER BY 1, 2",
        )
        .fetch_all(&mut *self.tx)
        .await?;
        Ok(rows
            .into_iter()
            .map(|(schema, name)| format!("{}.{}", quote(&schema), quote(&name)))
            .collect())
    }

    pub(crate) async fn count(&mut self, table: &TableInfo) -> Result<u64, BackupError> {
        let (rows,): (i64,) = sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "SELECT count(*) FROM {}",
            table.quoted()
        )))
        .fetch_one(&mut *self.tx)
        .await?;
        Ok(u64::try_from(rows).unwrap_or(0))
    }

    pub(crate) async fn blocks(&mut self, table: &TableInfo) -> Result<u64, BackupError> {
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "LOCK TABLE {} IN ACCESS SHARE MODE",
            table.quoted()
        )))
        .execute(&mut *self.tx)
        .await?;
        let (bytes,): (i64,) = sqlx::query_as("SELECT pg_relation_size($1::text::regclass)")
            .bind(table.quoted())
            .fetch_one(&mut *self.tx)
            .await?;
        Ok(u64::try_from(bytes).unwrap_or(0).div_ceil(BLOCK_BYTES))
    }

    /// The columns a `COPY` of the table carries: stored ones, in order.
    pub(crate) async fn columns(&mut self, table: &TableInfo) -> Result<Vec<String>, BackupError> {
        let rows: Vec<(String,)> = sqlx::query_as(
            "SELECT attname::text FROM pg_attribute
             WHERE attrelid = $1::text::regclass AND attnum > 0
               AND NOT attisdropped AND attgenerated = ''
             ORDER BY attnum",
        )
        .bind(table.quoted())
        .fetch_all(&mut *self.tx)
        .await?;
        Ok(rows.into_iter().map(|(name,)| name).collect())
    }

    pub(crate) async fn postgres_version(&mut self) -> Result<String, BackupError> {
        let (version,): (String,) = sqlx::query_as("SHOW server_version")
            .fetch_one(&mut *self.tx)
            .await?;
        Ok(version)
    }

    pub(crate) async fn schema_version(&mut self) -> Result<Option<i64>, BackupError> {
        let row: Option<(Option<i64>,)> =
            sqlx::query_as("SELECT max(version) FROM _sqlx_migrations")
                .fetch_optional(&mut *self.tx)
                .await?;
        Ok(row.and_then(|(version,)| version))
    }

    /// The rows stored in heap blocks `from..to` (`to` open when `None`) as `COPY` text,
    /// into `output`, stopping with [`CopyOutcome::TooLarge`] once `cap` bytes would be passed.
    /// Blocks partition the table's visible rows exactly, with no key to choose.
    pub(crate) async fn copy_blocks(
        &mut self,
        range: &BlockRange<'_>,
        output: &std::path::Path,
        cap: u64,
        cancel: &CancellationToken,
    ) -> Result<CopyOutcome, BackupError> {
        let BlockRange {
            table,
            columns,
            from,
            to,
        } = range;
        let list = columns
            .iter()
            .map(|name| quote(name))
            .collect::<Vec<_>>()
            .join(", ");
        let upper = (*to)
            .map(|block| format!(" AND ctid < '({block},0)'::tid"))
            .unwrap_or_default();
        let statement = format!(
            "COPY (SELECT {list} FROM {} WHERE ctid >= '({from},0)'::tid{upper}) TO STDOUT",
            table.quoted()
        );
        let mut file = BufWriter::new(tokio::fs::File::create(output).await?);
        let mut stream = self.tx.copy_out_raw(&statement).await?;
        let mut bytes = 0u64;
        let mut rows = 0u64;
        while let Some(chunk) = stream.try_next().await? {
            if cancel.is_cancelled() {
                return Err(BackupError::Cancelled);
            }
            bytes += chunk.len() as u64;
            if bytes > cap {
                drop(stream);
                drop(file);
                let _ = tokio::fs::remove_file(output).await;
                return Ok(CopyOutcome::TooLarge);
            }
            rows += chunk.iter().filter(|byte| **byte == b'\n').count() as u64;
            file.write_all(&chunk).await?;
        }
        file.flush().await?;
        Ok(CopyOutcome::Done { bytes, rows })
    }
}

#[cfg(test)]
mod tests;

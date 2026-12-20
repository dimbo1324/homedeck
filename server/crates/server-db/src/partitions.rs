//! Monthly partitions of `messages`. The indexer calls [`ensure`] for every month it is
//! about to write; the function in migration 0002 creates the partition and moves rows the
//! default partition caught.

use std::collections::HashSet;
use std::sync::Mutex;

use jiff::Timestamp;
use sqlx::PgPool;

use crate::{Result, to_db};

/// Remembers which months exist, so that a stream of messages costs one call per month.
#[derive(Default)]
pub struct PartitionCache {
    known: Mutex<HashSet<String>>,
}

impl PartitionCache {
    pub async fn ensure(&self, pool: &PgPool, at: Timestamp) -> Result<()> {
        let month = month_key(at);
        if self
            .known
            .lock()
            .map(|known| known.contains(&month))
            .unwrap_or(false)
        {
            return Ok(());
        }
        ensure(pool, at).await?;
        if let Ok(mut known) = self.known.lock() {
            known.insert(month);
        }
        Ok(())
    }
}

pub async fn ensure(pool: &PgPool, at: Timestamp) -> Result<String> {
    let (name,): (String,) = sqlx::query_as("SELECT hd_ensure_month_partition($1)")
        .bind(to_db(at))
        .fetch_one(pool)
        .await?;
    Ok(name)
}

fn month_key(at: Timestamp) -> String {
    at.strftime("%Y-%m").to_string()
}

#[cfg(test)]
mod tests;

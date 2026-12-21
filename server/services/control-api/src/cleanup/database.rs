//! Emptying the database for a cleanup. The tables are listed by name, twice: what goes and
//! what stays. A test reads the migrations and fails when a table is in neither list, so a
//! new table cannot be forgotten.

use server_common::subjects::{
    STREAM_DIGEST, STREAM_ENRICH, STREAM_LINK, STREAM_MEDIA, STREAM_MSG, StreamSpec,
};
use sqlx::PgPool;

use super::error::{Reason, StepFailure};
use super::files::Counts;
use crate::state::AppState;

/// Emptied in one transaction. The partitions of `messages` are emptied with their parent
/// and stay, so the indexer's cache of existing months stays true.
pub(crate) const DATA_TABLES: &[&str] = &[
    "messages",
    "message_media",
    "media_blobs",
    "links",
    "message_links",
    "embeddings",
    "archive_progress",
    "archive_state",
    "threads",
    "thread_members",
    "dup_clusters",
    "dup_members",
    "simhash_bands",
    "topics",
    "message_topics",
    "relevance",
    "sketches",
    "term_daily",
    "term_rollups",
    "chat_daily",
    "hot_items",
    "digests",
    "digest_feedback",
    "failed_jobs",
    "event_dedup",
    "process_figures",
    "system_reports",
    "storage_samples",
    "answer_cache",
    "agent_conversations",
    "agent_turns",
    "answer_ratings",
    "model_spending",
    "model_chain_days",
    "golden_runs",
    "facts",
];

/// The owner's own configuration and the system's memory of what was done: the tests hold every
/// table to one of the two lists.
#[cfg(test)]
pub(crate) const KEPT_TABLES: &[&str] = &[
    "_sqlx_migrations",
    "library_entries",
    "chats",
    "interest_examples",
    "golden_questions",
    "schedules",
    "heartbeat",
    "wake_events",
    "audit_log",
    "settings",
    "storage_parts",
];

/// The streams that carry data; the alert and job streams carry the system's own work.
pub(crate) const DATA_STREAMS: [StreamSpec; 5] = [
    STREAM_MSG,
    STREAM_MEDIA,
    STREAM_LINK,
    STREAM_ENRICH,
    STREAM_DIGEST,
];

pub(crate) fn truncate_sql() -> String {
    format!("TRUNCATE TABLE {} RESTART IDENTITY", DATA_TABLES.join(", "))
}

/// Bytes the data tables hold, partitions included, and the messages the chats count.
pub(crate) async fn measure(pool: &PgPool) -> Result<Counts, sqlx::Error> {
    let tables: Vec<String> = DATA_TABLES
        .iter()
        .map(|table| (*table).to_string())
        .collect();
    let (bytes,): (i64,) = sqlx::query_as(
        "SELECT COALESCE(sum(pg_total_relation_size(c.oid)), 0)::bigint
         FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace
         WHERE n.nspname = current_schema() AND c.relkind = 'r'
           AND (c.relname = ANY($1)
                OR c.oid IN (SELECT inhrelid FROM pg_inherits
                             WHERE inhparent = to_regclass('messages')))",
    )
    .bind(&tables)
    .fetch_one(pool)
    .await?;
    let (items,): (i64,) =
        sqlx::query_as("SELECT COALESCE(sum(message_count), 0)::bigint FROM chats")
            .fetch_one(pool)
            .await?;
    Ok(Counts {
        items: u64::try_from(items).unwrap_or(0),
        bytes: u64::try_from(bytes).unwrap_or(0),
    })
}

/// Empties the data tables and resets the chats' counters, in one transaction. What was
/// there is measured first so the result can say it.
pub(crate) async fn empty_tables(pool: &PgPool) -> Result<Counts, sqlx::Error> {
    let before = measure(pool).await?;
    let mut tx = pool.begin().await?;
    sqlx::query("SET LOCAL lock_timeout = '60s'")
        .execute(&mut *tx)
        .await?;
    sqlx::query(sqlx::AssertSqlSafe(truncate_sql()))
        .execute(&mut *tx)
        .await?;
    sqlx::query(
        "UPDATE chats SET message_count = 0, first_at = NULL, last_at = NULL, updated_at = now()",
    )
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(before)
}

/// Makes the database independent of the archive it was read from, before the archive goes:
/// no progress rows (an indexer that finds new parts would call every old one trimmed and
/// delete its rows), no recorded state hashes, and no message tied to a part's name (a later
/// trim of a new part with the same name would delete an old message).
pub(crate) async fn forget_archive(pool: &PgPool) -> Result<u64, sqlx::Error> {
    let mut tx = pool.begin().await?;
    sqlx::query("DELETE FROM archive_progress")
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM archive_state")
        .execute(&mut *tx)
        .await?;
    let detached =
        sqlx::query("UPDATE messages SET archive_part = NULL WHERE archive_part IS NOT NULL")
            .execute(&mut *tx)
            .await?
            .rows_affected();
    tx.commit().await?;
    Ok(detached)
}

/// Purges the data streams so that events of the removed data cannot bring rows back.
/// Returns how many events went.
pub(crate) async fn purge_streams(state: &AppState) -> Result<u64, StepFailure> {
    let jetstream = state.bus.jetstream();
    let mut purged = 0_u64;
    for spec in DATA_STREAMS {
        let stream = jetstream
            .get_stream(spec.name)
            .await
            .map_err(|error| StepFailure::new(Reason::Bus, error))?;
        let response = stream
            .purge()
            .await
            .map_err(|error| StepFailure::new(Reason::Bus, error))?;
        purged = purged.saturating_add(response.purged);
    }
    Ok(purged)
}

/// The whole database step: purge, empty, purge again for what was in flight.
pub(crate) async fn run(state: &AppState) -> Result<Counts, StepFailure> {
    purge_streams(state).await?;
    let removed = empty_tables(&state.pool).await?;
    purge_streams(state).await?;
    Ok(removed)
}

#[cfg(test)]
mod tests;

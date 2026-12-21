//! The tables of the reports: process figures, kept reports, daily samples. The only queries
//! the report modules run against Postgres.

use jiff::Timestamp;
use serde::Serialize;
use serde::de::DeserializeOwned;
use server_common::api::ReportKind;
use server_db::settings::{self, keys};
use server_db::{DbError, PgPool, Result, to_db};
use sqlx::FromRow;

use super::figures::{BUCKETS, FigureBook, Key, Sums};

/// Reports kept per kind, the newest.
pub(crate) const KEEP_REPORTS: i64 = 60;

const UPSERT_FIGURE: &str = "INSERT INTO process_figures AS f
        (day, service, process, label, outcome, count, total_ms, max_ms, buckets,
         tokens_in, tokens_out, events, bytes, chars, row_count)
     VALUES ($1::text::date, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15)
     ON CONFLICT (day, service, process, label, outcome) DO UPDATE SET
        count = f.count + EXCLUDED.count,
        total_ms = f.total_ms + EXCLUDED.total_ms,
        max_ms = GREATEST(f.max_ms, EXCLUDED.max_ms),
        buckets = ARRAY(
            SELECT t.a + t.b
            FROM unnest(f.buckets, EXCLUDED.buckets) WITH ORDINALITY AS t(a, b, n)
            ORDER BY t.n),
        tokens_in = f.tokens_in + EXCLUDED.tokens_in,
        tokens_out = f.tokens_out + EXCLUDED.tokens_out,
        events = f.events + EXCLUDED.events,
        bytes = f.bytes + EXCLUDED.bytes,
        chars = f.chars + EXCLUDED.chars,
        row_count = f.row_count + EXCLUDED.row_count";

/// Adds a window's figures and moves the log archive's watermark to `until` in one transaction:
/// either both happen or neither, so a window read twice (a failed run, run again) is counted
/// once, and one never counted cannot be skipped.
pub(crate) async fn commit_window(
    pool: &PgPool,
    book: &FigureBook,
    until: Timestamp,
) -> Result<()> {
    let mut tx = pool.begin().await?;
    for (key, sums) in book.entries() {
        sqlx::query(UPSERT_FIGURE)
            .bind(&key.day)
            .bind(&key.service)
            .bind(&key.process)
            .bind(&key.label)
            .bind(&key.outcome)
            .bind(sums.count)
            .bind(sums.total_ms)
            .bind(sums.max_ms)
            .bind(sums.buckets.to_vec())
            .bind(sums.tokens_in)
            .bind(sums.tokens_out)
            .bind(sums.events)
            .bind(sums.bytes)
            .bind(sums.chars)
            .bind(sums.row_count)
            .execute(&mut *tx)
            .await?;
    }
    settings::set_in(&mut *tx, keys::LOG_ARCHIVE_UNTIL, &until).await?;
    tx.commit().await?;
    Ok(())
}

#[derive(Debug, Clone, FromRow)]
pub(crate) struct FigureRow {
    pub(crate) day: String,
    pub(crate) service: String,
    pub(crate) process: String,
    pub(crate) label: String,
    pub(crate) outcome: String,
    pub(crate) count: i64,
    pub(crate) total_ms: i64,
    pub(crate) max_ms: i64,
    pub(crate) buckets: Vec<i64>,
    pub(crate) tokens_in: i64,
    pub(crate) tokens_out: i64,
    pub(crate) events: i64,
    pub(crate) bytes: i64,
    pub(crate) chars: i64,
    pub(crate) row_count: i64,
}

impl FigureRow {
    pub(crate) fn into_parts(self) -> (Key, Sums) {
        let mut buckets = [0_i64; BUCKETS];
        for (slot, value) in buckets.iter_mut().zip(self.buckets.iter()) {
            *slot = *value;
        }
        let sums = Sums {
            count: self.count,
            total_ms: self.total_ms,
            max_ms: self.max_ms,
            buckets,
            tokens_in: self.tokens_in,
            tokens_out: self.tokens_out,
            events: self.events,
            bytes: self.bytes,
            chars: self.chars,
            row_count: self.row_count,
        };
        let key = Key {
            day: self.day,
            service: self.service,
            process: self.process,
            label: self.label,
            outcome: self.outcome,
        };
        (key, sums)
    }
}

/// The figures of the UTC days `from` to `to`, both included, as `YYYY-MM-DD`.
pub(crate) async fn load_figures(pool: &PgPool, from: &str, to: &str) -> Result<Vec<FigureRow>> {
    Ok(sqlx::query_as(
        "SELECT day::text AS day, service, process, label, outcome, count, total_ms, max_ms,
                buckets, tokens_in, tokens_out, events, bytes, chars, row_count
         FROM process_figures
         WHERE day >= $1::text::date AND day <= $2::text::date",
    )
    .bind(from)
    .bind(to)
    .fetch_all(pool)
    .await?)
}

/// How many distinct days hold any figures.
pub(crate) async fn figure_days(pool: &PgPool) -> Result<i64> {
    let (days,): (i64,) = sqlx::query_as("SELECT count(DISTINCT day) FROM process_figures")
        .fetch_one(pool)
        .await?;
    Ok(days)
}

pub(crate) async fn save_report<T: Serialize>(
    pool: &PgPool,
    kind: ReportKind,
    at: Timestamp,
    report: &T,
) -> Result<()> {
    let payload =
        serde_json::to_value(report).map_err(|error| DbError::Invalid(error.to_string()))?;
    sqlx::query("INSERT INTO system_reports (kind, at, payload) VALUES ($1, $2, $3)")
        .bind(kind.as_str())
        .bind(to_db(at))
        .bind(payload)
        .execute(pool)
        .await?;
    sqlx::query(
        "DELETE FROM system_reports
         WHERE kind = $1 AND id NOT IN (
            SELECT id FROM system_reports WHERE kind = $1 ORDER BY id DESC LIMIT $2)",
    )
    .bind(kind.as_str())
    .bind(KEEP_REPORTS)
    .execute(pool)
    .await?;
    Ok(())
}

pub(crate) async fn latest_report<T: DeserializeOwned>(
    pool: &PgPool,
    kind: ReportKind,
) -> Result<Option<T>> {
    let row: Option<(serde_json::Value,)> = sqlx::query_as(
        "SELECT payload FROM system_reports WHERE kind = $1 ORDER BY id DESC LIMIT 1",
    )
    .bind(kind.as_str())
    .fetch_optional(pool)
    .await?;
    Ok(row.and_then(|(payload,)| serde_json::from_value(payload).ok()))
}

pub(crate) async fn save_sample(pool: &PgPool, day: &str, subject: &str, bytes: i64) -> Result<()> {
    sqlx::query(
        "INSERT INTO storage_samples (day, subject, bytes) VALUES ($1::text::date, $2, $3)
         ON CONFLICT (day, subject) DO UPDATE SET bytes = EXCLUDED.bytes, at = now()",
    )
    .bind(day)
    .bind(subject)
    .bind(bytes)
    .execute(pool)
    .await?;
    Ok(())
}

#[derive(Debug, Clone, FromRow)]
pub(crate) struct SampleRow {
    pub(crate) day: String,
    pub(crate) subject: String,
    pub(crate) bytes: i64,
}

/// Samples from the UTC day `from` on, the oldest first.
pub(crate) async fn load_samples(pool: &PgPool, from: &str) -> Result<Vec<SampleRow>> {
    Ok(sqlx::query_as(
        "SELECT day::text AS day, subject, bytes FROM storage_samples
         WHERE day >= $1::text::date ORDER BY day, subject",
    )
    .bind(from)
    .fetch_all(pool)
    .await?)
}

pub(crate) async fn has_sample(pool: &PgPool, day: &str, subject: &str) -> Result<bool> {
    let (found,): (bool,) = sqlx::query_as(
        "SELECT EXISTS (SELECT 1 FROM storage_samples WHERE day = $1::text::date AND subject = $2)",
    )
    .bind(day)
    .bind(subject)
    .fetch_one(pool)
    .await?;
    Ok(found)
}

#[cfg(test)]
mod tests;

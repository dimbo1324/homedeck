//! A trend is a deviation from the candidate's own norm (spec §6.8):
//! `z = (count − mean) / (std + 1)` against the previous equal periods.

use std::collections::HashMap;

use knowledge_core::hot::z_score;
use sqlx::PgPool;

use super::model::Window;
use crate::calendar;
use crate::error::Result;

/// The strongest deviation among `terms`, counted in `term_daily` over the chats, against
/// the `periods` equal periods before the window. The grain is whole days, so the window's
/// length is rounded to days and the current day counts as far as it has gone.
pub async fn term_z(
    pool: &PgPool,
    chat_ids: &[i64],
    terms: &[String],
    window: Window,
    periods: usize,
) -> Result<f64> {
    if terms.is_empty() || chat_ids.is_empty() {
        return Ok(0.0);
    }
    let length = window.days();
    let end_day = calendar::utc_day(window.to).to_string();
    let span = i32::try_from(periods + 1)
        .unwrap_or(i32::MAX)
        .saturating_mul(length);
    let rows: Vec<(String, i32, i64)> = sqlx::query_as(
        "SELECT term, (($3::date - day) / $4::int4)::int4 AS bucket, sum(count)::int8
         FROM term_daily
         WHERE chat_id = ANY($1) AND term = ANY($2)
           AND day <= $3::date AND day > ($3::date - $5::int4)
         GROUP BY term, bucket",
    )
    .bind(chat_ids)
    .bind(terms)
    .bind(&end_day)
    .bind(length)
    .bind(span)
    .fetch_all(pool)
    .await?;

    Ok(strongest_z(&term_series(rows, periods)))
}

/// Per term, the counts of the current period (index 0) and of each earlier one; buckets
/// outside `0..=periods` are dropped.
pub fn term_series(rows: Vec<(String, i32, i64)>, periods: usize) -> HashMap<String, Vec<f64>> {
    let mut series: HashMap<String, Vec<f64>> = HashMap::new();
    for (term, bucket, total) in rows {
        let Ok(index) = usize::try_from(bucket) else {
            continue;
        };
        if index > periods {
            continue;
        }
        series.entry(term).or_insert_with(|| vec![0.0; periods + 1])[index] = total as f64;
    }
    series
}

/// The strongest deviation of any term from its own history; no term, no trend.
pub fn strongest_z(series: &HashMap<String, Vec<f64>>) -> f64 {
    series
        .values()
        .map(|counts| z_score(counts[0], &counts[1..]))
        .fold(0.0f64, f64::max)
}

/// The counts of the `periods` periods before the window, nearest first, from
/// `(bucket, count)` rows; buckets outside `0..periods` are dropped.
pub fn cluster_history(rows: Vec<(i32, i64)>, periods: usize) -> Vec<f64> {
    let mut history = vec![0.0; periods];
    for (bucket, total) in rows {
        if let Ok(index) = usize::try_from(bucket)
            && index < periods
        {
            history[index] = total as f64;
        }
    }
    history
}

/// A cluster's copies in the window against its copies in each of the previous periods.
pub async fn cluster_z(
    pool: &PgPool,
    cluster_id: i64,
    copies: f64,
    window: Window,
    periods: usize,
) -> Result<f64> {
    let length = window.seconds();
    let back = i64::try_from(periods)
        .unwrap_or(i64::MAX)
        .saturating_mul(length);
    let earliest = window
        .from
        .checked_sub(jiff::SignedDuration::from_secs(back))
        .unwrap_or(jiff::Timestamp::MIN);
    let rows: Vec<(i32, i64)> = sqlx::query_as(
        "SELECT FLOOR(EXTRACT(EPOCH FROM ($2::timestamptz - m.date))::float8 / $3::float8)::int4 AS bucket,
                count(*)::int8
         FROM dup_members dm
         JOIN messages m ON m.chat_id = dm.chat_id AND m.msg_id = dm.msg_id
         WHERE dm.cluster_id = $1 AND m.date >= $4 AND m.date < $2 AND m.deleted_at IS NULL
         GROUP BY 1",
    )
    .bind(cluster_id)
    .bind(server_db::to_db(window.from))
    .bind(length as f64)
    .bind(server_db::to_db(earliest))
    .fetch_all(pool)
    .await?;
    Ok(z_score(copies, &cluster_history(rows, periods)))
}

#[cfg(test)]
mod tests;

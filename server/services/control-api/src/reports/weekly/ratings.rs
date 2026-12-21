//! The ratings part of the weekly report (Q73 item 10): thumbs counted from `answer_ratings`,
//! this week against the week before, grouped by the alias that wrote the answer and whether
//! the cache gave it. Only counts and aliases: no question and no answer text is read.

use std::collections::BTreeMap;

use jiff::{SignedDuration, Timestamp};
use server_common::api::{RatingGroup, RatingsWeek};
use server_db::{PgPool, to_db};

use super::super::ReportError;

pub(crate) struct RatingRow {
    pub(crate) alias: String,
    pub(crate) cached: bool,
    pub(crate) this_week: bool,
    pub(crate) up: i64,
    pub(crate) down: i64,
}

/// `up / (up + down)` in percent; `None` when nothing was rated.
pub(crate) fn share(up: i64, down: i64) -> Option<f64> {
    let total = up.saturating_add(down);
    (total > 0).then(|| up as f64 * 100.0 / total as f64)
}

pub(crate) fn tally(rows: &[RatingRow], answers: i64) -> RatingsWeek {
    let mut week = RatingsWeek {
        answers,
        ..RatingsWeek::default()
    };
    let mut groups: BTreeMap<(String, bool), (i64, i64)> = BTreeMap::new();
    for row in rows {
        if row.this_week {
            week.up = week.up.saturating_add(row.up);
            week.down = week.down.saturating_add(row.down);
            let group = groups.entry((row.alias.clone(), row.cached)).or_default();
            group.0 = group.0.saturating_add(row.up);
            group.1 = group.1.saturating_add(row.down);
        } else {
            week.previous_up = week.previous_up.saturating_add(row.up);
            week.previous_down = week.previous_down.saturating_add(row.down);
        }
    }
    week.good_percent = share(week.up, week.down);
    week.previous_good_percent = share(week.previous_up, week.previous_down);
    week.groups = groups
        .into_iter()
        .map(|((alias, cached), (up, down))| RatingGroup {
            alias,
            cached,
            up,
            down,
            good_percent: share(up, down),
        })
        .collect();
    week.groups.sort_by(|a, b| {
        (b.up + b.down)
            .cmp(&(a.up + a.down))
            .then_with(|| a.alias.cmp(&b.alias))
    });
    week
}

pub(crate) async fn load(pool: &PgPool, now: Timestamp) -> Result<RatingsWeek, ReportError> {
    let week_ago = now
        .checked_sub(SignedDuration::from_hours(7 * 24))
        .map_err(|error| ReportError::Source(error.to_string()))?;
    let two_weeks_ago = week_ago
        .checked_sub(SignedDuration::from_hours(7 * 24))
        .map_err(|error| ReportError::Source(error.to_string()))?;
    let rows: Vec<(String, bool, bool, i64, i64)> = sqlx::query_as(
        "SELECT COALESCE(t.alias, 'none') AS alias, t.cached, (r.rated_at >= $2) AS this_week,
                count(*) FILTER (WHERE r.rating = 1)::bigint,
                count(*) FILTER (WHERE r.rating = -1)::bigint
         FROM answer_ratings r JOIN agent_turns t ON t.id = r.answer_id
         WHERE r.rated_at >= $1 AND r.rated_at <= $3
         GROUP BY 1, 2, 3",
    )
    .bind(to_db(two_weeks_ago))
    .bind(to_db(week_ago))
    .bind(to_db(now))
    .fetch_all(pool)
    .await?;
    let (answers,): (i64,) = sqlx::query_as(
        "SELECT count(*)::bigint FROM agent_turns
         WHERE role = 'assistant' AND at >= $1 AND at <= $2",
    )
    .bind(to_db(week_ago))
    .bind(to_db(now))
    .fetch_one(pool)
    .await?;
    let rows: Vec<RatingRow> = rows
        .into_iter()
        .map(|(alias, cached, this_week, up, down)| RatingRow {
            alias,
            cached,
            this_week,
            up,
            down,
        })
        .collect();
    Ok(tally(&rows, answers))
}

#[cfg(test)]
mod tests;

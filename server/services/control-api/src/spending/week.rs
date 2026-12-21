//! The weekly report's spending lines: the last seven counting days of every alias, each day
//! compared with the limit and the warning percent in force now.

use std::collections::BTreeMap;

use jiff::{SignedDuration, Timestamp};
use server_common::api::SpendingWeek;
use server_common::config::SpendingConfig;
use server_common::spending::day_of;

use crate::state::AppState;

const DAYS: i64 = 7;

pub(crate) async fn lines(
    state: &AppState,
    now: Timestamp,
) -> Result<Vec<SpendingWeek>, sqlx::Error> {
    let zone = state.config.spending_zone();
    let to = day_of(now, &zone);
    let from = day_of(
        now.checked_sub(SignedDuration::from_hours((DAYS - 1) * 24))
            .unwrap_or(now),
        &zone,
    );
    let days: Vec<(String, String, i64)> = sqlx::query_as(
        "SELECT day::text, alias, sum(tokens_in + tokens_out)::bigint FROM model_spending
         WHERE day >= $1::text::date AND day <= $2::text::date GROUP BY day, alias",
    )
    .bind(&from)
    .bind(&to)
    .fetch_all(&state.pool)
    .await?;
    let chains: Vec<(String, i64, i64, i64)> = sqlx::query_as(
        "SELECT alias, sum(refused)::bigint, sum(degraded)::bigint, sum(exhausted)::bigint
         FROM model_chain_days WHERE day >= $1::text::date AND day <= $2::text::date
         GROUP BY alias",
    )
    .bind(&from)
    .bind(&to)
    .fetch_all(&state.pool)
    .await?;
    Ok(summarise(&state.config.spending, &days, &chains))
}

pub(crate) fn summarise(
    config: &SpendingConfig,
    days: &[(String, String, i64)],
    chains: &[(String, i64, i64, i64)],
) -> Vec<SpendingWeek> {
    let mut weeks: BTreeMap<&str, SpendingWeek> = BTreeMap::new();
    let line = |alias: &str| SpendingWeek {
        alias: alias.to_string(),
        tokens: 0,
        days_warned: 0,
        days_at_limit: 0,
        refused: 0,
        degraded: 0,
        exhausted: 0,
    };
    for (_, alias, tokens) in days {
        let week = weeks.entry(alias).or_insert_with(|| line(alias));
        week.tokens += tokens;
        let used = u64::try_from(*tokens).unwrap_or(0);
        if let Some(limit) = config.limit_for(alias) {
            if used >= limit {
                week.days_at_limit += 1;
            } else if used >= config.warn_at(limit) {
                week.days_warned += 1;
            }
        }
    }
    for (alias, refused, degraded, exhausted) in chains {
        let week = weeks.entry(alias).or_insert_with(|| line(alias));
        week.refused += refused;
        week.degraded += degraded;
        week.exhausted += exhausted;
    }
    weeks.into_values().collect()
}

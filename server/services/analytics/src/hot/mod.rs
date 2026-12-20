//! Hot items (spec §6.8): for the last day, week and month ending now, every discussion,
//! duplicate cluster and topic active in the window gets a score from
//! `knowledge_core::hot::score`, and the scored list is stored in `hot_items` for the digest
//! builder and `/hot`. Weights come from `server.toml`, or from the fit over the owner's
//! feedback once there is enough of it.

pub mod candidates;
pub mod enrich;
pub mod fit;
pub mod model;
pub mod store;
pub mod trend;

use jiff::{SignedDuration, Timestamp};
use knowledge_core::hot::{self as formula, Penalties, Weights};
use server_common::bus::Delivery;
use server_common::config::HotConfig;
use server_common::events::PeriodJob;
use sqlx::PgPool;
use tokio_util::sync::CancellationToken;

use self::model::{Candidate, Scored, Window};
use crate::calendar;
use crate::error::{AnalyticsError, Result};

const STANDARD_DAYS: [i64; 3] = [1, 7, 30];
const DEFAULT_TREND_PERIODS: usize = 8;

pub async fn run(
    pool: &PgPool,
    config: &HotConfig,
    job: &PeriodJob,
    cancel: &CancellationToken,
    delivery: &Delivery,
) -> Result<()> {
    let now = calendar::whole_seconds(Timestamp::now());
    let windows = windows_for(job, now);

    match fit::refit(pool, &config.weights).await {
        Ok(fit::Outcome::Updated(verdicts)) => tracing::info!(verdicts, "hot weights refitted from feedback"),
        Ok(fit::Outcome::TooFewVerdicts(verdicts)) => tracing::debug!(verdicts, "too little feedback to fit weights"),
        Ok(fit::Outcome::NotFitted) => tracing::info!("the weight fit did not converge; keeping the current weights"),
        Err(error) => tracing::warn!(%error, "fitting the hot weights failed; keeping the current weights"),
    }
    let (weights, penalties) = store::resolve(pool, config).await?;
    let periods = match config.trend_weeks {
        0 => DEFAULT_TREND_PERIODS,
        weeks => usize::try_from(weeks).unwrap_or(DEFAULT_TREND_PERIODS),
    };

    for window in windows {
        let scored = score_window(pool, window, periods, &weights, &penalties, cancel).await?;
        store::replace(pool, window, &scored).await?;
        tracing::info!(items = scored.len(), days = window.days(), "hot items stored");
        delivery.in_progress().await;
    }
    let pruned = store::prune(pool).await?;
    if pruned > 0 {
        tracing::debug!(pruned, "old hot items dropped");
    }
    Ok(())
}

fn windows_for(job: &PeriodJob, now: Timestamp) -> Vec<Window> {
    let day = SignedDuration::from_hours(24);
    match (job.from, job.to) {
        (None, None) => STANDARD_DAYS
            .iter()
            .map(|days| Window {
                from: now.checked_sub(day * (*days as i32)).unwrap_or(now),
                to: now,
            })
            .collect(),
        (from, to) => {
            let to = to.unwrap_or(now);
            let from = from.unwrap_or_else(|| to.checked_sub(day * 7).unwrap_or(to));
            if from < to { vec![Window { from, to }] } else { Vec::new() }
        }
    }
}

pub async fn score_window(
    pool: &PgPool,
    window: Window,
    periods: usize,
    weights: &Weights,
    penalties: &Penalties,
    cancel: &CancellationToken,
) -> Result<Vec<Scored>> {
    let mut candidates: Vec<Candidate> = candidates::threads(pool, window).await?;
    candidates.extend(candidates::clusters(pool, window).await?);
    candidates.extend(candidates::topics(pool, window).await?);

    let mut scored = Vec::with_capacity(candidates.len());
    for mut candidate in candidates {
        if cancel.is_cancelled() {
            return Err(AnalyticsError::Stopping);
        }
        enrich::enrich(pool, window, periods, &mut candidate).await?;
        let score = formula::score(&candidate.features, weights, penalties);
        if score.is_finite() {
            scored.push(Scored { candidate, score });
        }
    }
    scored.sort_by(|a, b| b.score.total_cmp(&a.score));
    Ok(scored)
}

#[cfg(test)]
mod tests;

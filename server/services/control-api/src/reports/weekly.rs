//! The weekly evolution report (Q73 item 11): this week against the previous four, from the
//! daily figures of every process and the daily samples of sizes and free space.

use jiff::{SignedDuration, Timestamp};
use server_common::api::WeeklyReport;
use server_common::logging::note;
use server_db::{PgPool, to_db};

use self::analysis::Input;
use super::figures::{Key, Sums};
use super::store;
use super::{ReportError, utc_day};
use crate::spending;
use crate::state::AppState;

mod analysis;
mod observe;
mod ratings;
mod storage;

const WEEK_DAYS: i64 = 7;
const HISTORY_DAYS: i64 = 35;
const ENOUGH_HISTORY_DAYS: i64 = 10;
const WEEKS_OF_MESSAGES: usize = 5;
const WEEK_SECONDS: i64 = 7 * 24 * 3600;

fn days_before(now: Timestamp, days: i64) -> Result<Timestamp, ReportError> {
    now.checked_sub(SignedDuration::from_hours(days * 24))
        .map_err(|error| ReportError::Source(error.to_string()))
}

pub(crate) async fn build(state: &AppState) -> Result<WeeklyReport, ReportError> {
    let now = Timestamp::now();
    let week_start = utc_day(days_before(now, WEEK_DAYS - 1)?);
    let history_start = utc_day(days_before(now, HISTORY_DAYS - 1)?);
    let rows = store::load_figures(&state.pool, &history_start, &utc_day(now)).await?;
    let figures: Vec<(Key, Sums)> = rows.into_iter().map(store::FigureRow::into_parts).collect();
    let history_days = store::figure_days(&state.pool).await?;
    let enough_history = history_days >= ENOUGH_HISTORY_DAYS;
    let samples = store::load_samples(&state.pool, &history_start).await?;
    let messages_weeks = messages_per_week(&state.pool, now).await?;
    let catalog = preset_catalog(state).await;
    let input = Input {
        figures: &figures,
        week_start: &week_start,
        history_start: &history_start,
        enough_history,
        preset_catalog: catalog.as_deref(),
    };
    let speeds = analysis::speeds(&input);
    let failures = analysis::failures(&input);
    let mut report = WeeklyReport {
        at: now,
        week_from: days_before(now, WEEK_DAYS)?,
        week_to: now,
        history_days: u32::try_from(history_days).unwrap_or(u32::MAX),
        enough_history,
        slowest: speeds.slowest,
        slower: speeds.slower,
        failures: failures.frequent,
        new_failures: failures.new,
        tools: analysis::tools(&input),
        commands: analysis::commands(&input),
        presets: analysis::presets(&input),
        models: analysis::models(&input),
        ratings: ratings::load(&state.pool, now).await?,
        spending: spending::week_lines(state, now).await?,
        growth: storage::growth(&samples, &messages_weeks),
        disk_forecasts: storage::forecasts(&samples),
        observations: Vec::new(),
    };
    report.observations = observe::observe(&report);
    note("observations", report.observations.len());
    note("history_days", history_days);
    Ok(report)
}

/// Messages dated in each of the last five weeks (this week first); one grouped read of an
/// indexed column.
async fn messages_per_week(pool: &PgPool, now: Timestamp) -> Result<Vec<i64>, ReportError> {
    let rows: Vec<(i32, i64)> = sqlx::query_as(
        "SELECT floor(extract(epoch FROM ($1::timestamptz - date))::float8 / $2::float8)::int AS week,
                count(*)::bigint
         FROM messages
         WHERE date <= $1::timestamptz
           AND date > $1::timestamptz - make_interval(secs => $3::double precision)
         GROUP BY 1",
    )
    .bind(to_db(now))
    .bind(WEEK_SECONDS as f64)
    .bind((WEEK_SECONDS * WEEKS_OF_MESSAGES as i64) as f64)
    .fetch_all(pool)
    .await?;
    let mut weeks = vec![0_i64; WEEKS_OF_MESSAGES];
    for (week, count) in rows {
        if let Some(slot) = usize::try_from(week)
            .ok()
            .and_then(|index| weeks.get_mut(index))
        {
            *slot = count;
        }
    }
    Ok(weeks)
}

/// The ids of the prompt presets the bot offers; `None` when there is no file to read.
async fn preset_catalog(state: &AppState) -> Option<Vec<String>> {
    let path = state.env.paths.config.join("presets.toml");
    let text = tokio::fs::read_to_string(path).await.ok()?;
    Some(preset_ids(&text))
}

pub(crate) fn preset_ids(text: &str) -> Vec<String> {
    let Ok(table) = text.parse::<toml::Table>() else {
        return Vec::new();
    };
    table
        .get("preset")
        .and_then(toml::Value::as_array)
        .map(|presets| {
            presets
                .iter()
                .filter_map(|preset| preset.get("id")?.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod tests;

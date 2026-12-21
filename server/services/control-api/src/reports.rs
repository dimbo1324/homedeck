//! The system's reports on itself (Q72 items 4 and 5, Q73 items 1 and 11): the daily figures of
//! every process, the morning and the weekly report, and the disk watch.
//!
//! A scheduled report is built, kept in `system_reports` (the newest sixty of each kind) and
//! announced as an alert whose code names the report; the bot fetches it through the API and
//! renders it, so there is one typed document and no text on the bus.

use jiff::Timestamp;
use jiff::tz::TimeZone;
use serde_json::json;
use server_common::CommonError;
use server_common::api::{MorningReport, ReportKind, Verdict, WeeklyReport};
use server_common::events::AlertLevel;
use server_common::logging::{note, observe};
use server_common::process;

use crate::state::AppState;

pub(crate) mod disk_watch;
pub(crate) mod figures;
pub(crate) mod format;
mod morning;
pub(crate) mod store;
mod volumes;
mod weekly;

#[derive(Debug, thiserror::Error)]
pub(crate) enum ReportError {
    #[error("database: {0}")]
    Db(#[from] server_db::DbError),
    #[error("database: {0}")]
    Sql(#[from] sqlx::Error),
    #[error("{0}")]
    Source(String),
    #[error("bus: {0}")]
    Bus(#[from] CommonError),
}

/// The UTC day of an instant, `YYYY-MM-DD`: the day the figures and samples are kept under.
pub(crate) fn utc_day(at: Timestamp) -> String {
    at.to_zoned(TimeZone::UTC).date().to_string()
}

/// The newest morning report, or, with `fresh` (or when none was ever made), one built now.
pub(crate) async fn morning(state: &AppState, fresh: bool) -> Result<MorningReport, ReportError> {
    let span = process!("control.report", kind = "morning");
    observe(span, async {
        if !fresh && let Some(kept) = store::latest_report(&state.pool, ReportKind::Morning).await?
        {
            note("kept", true);
            return Ok::<_, ReportError>(kept);
        }
        let report = morning::build(state).await?;
        store::save_report(&state.pool, ReportKind::Morning, report.at, &report).await?;
        Ok::<_, ReportError>(report)
    })
    .await
}

/// The newest weekly report, or, with `fresh` (or when none was ever made), one built now.
pub(crate) async fn weekly(state: &AppState, fresh: bool) -> Result<WeeklyReport, ReportError> {
    let span = process!("control.report", kind = "weekly");
    observe(span, async {
        if !fresh && let Some(kept) = store::latest_report(&state.pool, ReportKind::Weekly).await? {
            note("kept", true);
            return Ok::<_, ReportError>(kept);
        }
        let report = weekly::build(state).await?;
        store::save_report(&state.pool, ReportKind::Weekly, report.at, &report).await?;
        Ok::<_, ReportError>(report)
    })
    .await
}

/// A scheduled run: build, keep and announce. Returns what the job records as its result.
pub(crate) async fn run_scheduled(
    state: &AppState,
    kind: ReportKind,
) -> Result<String, ReportError> {
    let (level, message, summary) = match kind {
        ReportKind::Morning => {
            let report = morning(state, true).await?;
            match report.verdict {
                Verdict::Fine => (
                    AlertLevel::Info,
                    "Утренний отчёт готов: всё в порядке.",
                    "morning report delivered: fine".to_string(),
                ),
                Verdict::Look => (
                    AlertLevel::Warning,
                    "Утренний отчёт готов: есть на что посмотреть.",
                    format!(
                        "morning report delivered: look, {} reasons",
                        report.reasons.len()
                    ),
                ),
            }
        }
        ReportKind::Weekly => {
            let report = weekly(state, true).await?;
            (
                AlertLevel::Info,
                "Отчёт недели о развитии системы готов.",
                format!(
                    "weekly report delivered, {} observations",
                    report.observations.len()
                ),
            )
        }
    };
    state
        .bus
        .alert(
            level,
            kind.alert_code(),
            message,
            json!({ "kind": kind.as_str() }),
        )
        .await?;
    Ok(summary)
}

#[cfg(test)]
mod tests;

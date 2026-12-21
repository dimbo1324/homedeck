//! The built-in jobs (spec 6.14), `server.toml` overrides, and the `schedules` table.

use std::str::FromStr;
use std::time::Duration;

use jiff::Timestamp;
use jiff::tz::TimeZone;
use serde_json::{Value, json};
use server_common::api::JobView;
use server_common::config::ServerConfig;
use server_common::subjects;
use server_db::{PgPool, Result, opt_from_db, to_db};
use sqlx::FromRow;

use crate::cron::{CronError, CronSchedule};

const THREE_DAYS: Duration = Duration::from_secs(3 * 24 * 3600);
const MORNING_CATCHUP: Duration = Duration::from_secs(12 * 3600);
const WEEKLY_CATCHUP: Duration = Duration::from_secs(2 * 24 * 3600);
pub(crate) const BACKUP_JOB: &str = "backup";
pub(crate) const BACKUP_CHECK_JOB: &str = "backup_check";
pub(crate) const RETENTION_JOB: &str = "retention";
pub(crate) const MARKDOWN_EXPORT_JOB: &str = "markdown_export";
pub(crate) const SECRETS_JOB: &str = "secrets_check";
pub(crate) const REPORT_MORNING_JOB: &str = "report_morning";
pub(crate) const REPORT_WEEKLY_JOB: &str = "report_weekly";
pub(crate) const DIGEST_PREFIX: &str = "digest.";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Misfire {
    RunOnce,
    Skip,
    RunAll,
}

impl Misfire {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::RunOnce => "run_once",
            Self::Skip => "skip",
            Self::RunAll => "run_all",
        }
    }

    pub(crate) fn parse(value: &str) -> Self {
        match value {
            "run_once" => Self::RunOnce,
            "run_all" => Self::RunAll,
            _ => Self::Skip,
        }
    }
}

#[derive(Debug, Clone)]
pub(crate) struct ScheduleSpec {
    pub(crate) name: String,
    pub(crate) cron: String,
    pub(crate) enabled: bool,
    pub(crate) misfire: Misfire,
    pub(crate) max_catchup: Option<Duration>,
    pub(crate) payload: Value,
}

#[derive(Debug, thiserror::Error)]
pub(crate) enum ScheduleError {
    #[error("schedule `{name}`: {source}")]
    Cron { name: String, source: CronError },
}

fn period_job(
    name: &str,
    cron: &str,
    misfire: Misfire,
    enabled: bool,
    subject: &str,
) -> ScheduleSpec {
    ScheduleSpec {
        name: name.to_string(),
        cron: cron.to_string(),
        enabled,
        misfire,
        max_catchup: None,
        payload: json!({ "kind": "period", "subject": subject }),
    }
}

/// The default jobs, with the `[[digest.schedule]]` entries and `[[schedules]]` overrides of
/// `server.toml` applied. A cron expression that does not parse is an error at start.
pub(crate) fn build_specs(config: &ServerConfig) -> Result<Vec<ScheduleSpec>, ScheduleError> {
    let mut specs = vec![
        period_job(
            "reconcile",
            "0 10 * * * *",
            Misfire::Skip,
            true,
            subjects::JOB_RECONCILE,
        ),
        period_job(
            "rollups",
            "0 5 * * * *",
            Misfire::Skip,
            true,
            subjects::JOB_ROLLUPS,
        ),
        period_job(
            "hot",
            "0 15 */6 * * *",
            Misfire::Skip,
            true,
            subjects::JOB_HOT,
        ),
        period_job(
            "topics",
            "0 0 2 * * *",
            Misfire::RunOnce,
            true,
            subjects::JOB_TOPICS,
        ),
        ScheduleSpec {
            name: BACKUP_JOB.to_string(),
            cron: "0 0 3 * * *".to_string(),
            enabled: true,
            misfire: Misfire::RunOnce,
            max_catchup: None,
            payload: json!({ "kind": "backup" }),
        },
        ScheduleSpec {
            name: BACKUP_CHECK_JOB.to_string(),
            cron: "0 0 4 1 * *".to_string(),
            enabled: true,
            misfire: Misfire::RunOnce,
            max_catchup: None,
            payload: json!({ "kind": "backup_check" }),
        },
        ScheduleSpec {
            name: RETENTION_JOB.to_string(),
            cron: "0 40 3 * * *".to_string(),
            enabled: true,
            misfire: Misfire::RunOnce,
            max_catchup: Some(MORNING_CATCHUP),
            payload: json!({ "kind": "retention" }),
        },
        ScheduleSpec {
            name: SECRETS_JOB.to_string(),
            cron: "0 30 7 * * *".to_string(),
            enabled: true,
            misfire: Misfire::RunOnce,
            max_catchup: Some(MORNING_CATCHUP),
            payload: json!({ "kind": "secrets_check" }),
        },
        ScheduleSpec {
            name: MARKDOWN_EXPORT_JOB.to_string(),
            cron: "0 50 3 * * *".to_string(),
            enabled: false,
            misfire: Misfire::Skip,
            max_catchup: None,
            payload: json!({ "kind": "markdown_export" }),
        },
        ScheduleSpec {
            name: REPORT_MORNING_JOB.to_string(),
            cron: "0 0 8 * * *".to_string(),
            enabled: true,
            misfire: Misfire::RunOnce,
            max_catchup: Some(MORNING_CATCHUP),
            payload: json!({ "kind": "report", "report": "morning" }),
        },
        ScheduleSpec {
            name: REPORT_WEEKLY_JOB.to_string(),
            cron: "0 0 9 * * 1".to_string(),
            enabled: true,
            misfire: Misfire::RunOnce,
            max_catchup: Some(WEEKLY_CATCHUP),
            payload: json!({ "kind": "report", "report": "weekly" }),
        },
        period_job(
            "golden",
            "0 0 5 * * *",
            Misfire::Skip,
            false,
            subjects::JOB_GOLDEN,
        ),
    ];
    for schedule in &config.digest.schedule {
        let name = schedule.name.trim();
        if name.is_empty() {
            continue;
        }
        specs.push(ScheduleSpec {
            name: format!("{DIGEST_PREFIX}{name}"),
            cron: schedule.cron.clone(),
            enabled: schedule.enabled,
            misfire: Misfire::RunOnce,
            max_catchup: Some(THREE_DAYS),
            payload: json!({
                "kind": "digest",
                "schedule": name,
                "period_days": schedule.period_days.max(1),
                "chat_tags": schedule.chats_tags,
                "target": schedule.target,
            }),
        });
    }
    for over in &config.schedules {
        let Some(spec) = specs.iter_mut().find(|spec| spec.name == over.name) else {
            tracing::warn!(name = %over.name, "a [[schedules]] override names no known job");
            continue;
        };
        if let Some(cron) = &over.cron {
            spec.cron = cron.clone();
        }
        if let Some(enabled) = over.enabled {
            spec.enabled = enabled;
        }
    }
    for spec in &specs {
        CronSchedule::from_str(&spec.cron).map_err(|source| ScheduleError::Cron {
            name: spec.name.clone(),
            source,
        })?;
    }
    Ok(specs)
}

#[derive(Debug, Clone, FromRow)]
pub(crate) struct ScheduleRow {
    pub(crate) name: String,
    pub(crate) cron: String,
    pub(crate) tz: String,
    pub(crate) enabled: bool,
    pub(crate) misfire: String,
    pub(crate) max_catchup_s: Option<i64>,
    pub(crate) payload: Value,
    pub(crate) last_run_at: Option<jiff_sqlx::Timestamp>,
    pub(crate) next_run_at: Option<jiff_sqlx::Timestamp>,
    pub(crate) last_result: Option<String>,
}

const COLUMNS: &str = "name, cron, tz, enabled, misfire, EXTRACT(EPOCH FROM max_catchup)::bigint AS max_catchup_s, \
     payload, last_run_at, next_run_at, last_result";

impl ScheduleRow {
    pub(crate) fn zone(&self, fallback: &TimeZone) -> TimeZone {
        TimeZone::get(&self.tz).unwrap_or_else(|_| fallback.clone())
    }

    pub(crate) fn cron(&self) -> Option<CronSchedule> {
        CronSchedule::from_str(&self.cron).ok()
    }

    pub(crate) fn misfire(&self) -> Misfire {
        Misfire::parse(&self.misfire)
    }

    pub(crate) fn next(&self) -> Option<Timestamp> {
        opt_from_db(self.next_run_at)
    }

    pub(crate) fn last(&self) -> Option<Timestamp> {
        opt_from_db(self.last_run_at)
    }

    pub(crate) fn max_catchup(&self) -> Option<Duration> {
        self.max_catchup_s
            .and_then(|seconds| u64::try_from(seconds).ok())
            .map(Duration::from_secs)
    }

    pub(crate) fn view(&self) -> JobView {
        JobView {
            name: self.name.clone(),
            cron: self.cron.clone(),
            timezone: self.tz.clone(),
            enabled: self.enabled,
            misfire: self.misfire.clone(),
            last_run_at: self.last(),
            next_run_at: self.next(),
            last_result: self.last_result.clone(),
        }
    }
}

pub(crate) async fn seed(
    pool: &PgPool,
    specs: &[ScheduleSpec],
    zone_name: &str,
    zone: &TimeZone,
) -> Result<()> {
    let now = Timestamp::now();
    for spec in specs {
        let next = CronSchedule::from_str(&spec.cron)
            .ok()
            .and_then(|cron| cron.next_after(now, zone));
        sqlx::query(
            "INSERT INTO schedules (name, cron, tz, enabled, misfire, max_catchup, payload, next_run_at)
             VALUES ($1, $2, $3, $4, $5, make_interval(secs => $6::double precision), $7, $8)
             ON CONFLICT (name) DO UPDATE SET
                cron = EXCLUDED.cron, tz = EXCLUDED.tz, enabled = EXCLUDED.enabled,
                misfire = EXCLUDED.misfire, max_catchup = EXCLUDED.max_catchup, payload = EXCLUDED.payload,
                next_run_at = CASE
                    WHEN schedules.cron IS DISTINCT FROM EXCLUDED.cron
                      OR schedules.tz IS DISTINCT FROM EXCLUDED.tz
                      OR schedules.enabled IS DISTINCT FROM EXCLUDED.enabled
                      OR schedules.next_run_at IS NULL
                    THEN EXCLUDED.next_run_at ELSE schedules.next_run_at END",
        )
        .bind(&spec.name)
        .bind(&spec.cron)
        .bind(zone_name)
        .bind(spec.enabled)
        .bind(spec.misfire.as_str())
        .bind(spec.max_catchup.map(|duration| duration.as_secs_f64()))
        .bind(&spec.payload)
        .bind(next.map(to_db))
        .execute(pool)
        .await?;
    }
    let names: Vec<String> = specs.iter().map(|spec| spec.name.clone()).collect();
    sqlx::query("DELETE FROM schedules WHERE name <> ALL($1)")
        .bind(&names)
        .execute(pool)
        .await?;
    Ok(())
}

pub(crate) async fn all(pool: &PgPool) -> Result<Vec<ScheduleRow>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} FROM schedules ORDER BY name"
    )))
    .fetch_all(pool)
    .await?)
}

pub(crate) async fn get(pool: &PgPool, name: &str) -> Result<Option<ScheduleRow>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} FROM schedules WHERE name = $1"
    )))
    .bind(name)
    .fetch_optional(pool)
    .await?)
}

pub(crate) async fn due(pool: &PgPool, now: Timestamp) -> Result<Vec<ScheduleRow>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} FROM schedules WHERE enabled AND next_run_at IS NOT NULL AND next_run_at <= $1
         ORDER BY next_run_at"
    )))
    .bind(to_db(now))
    .fetch_all(pool)
    .await?)
}

/// Moves `next_run_at` on, only if nobody else did: the claim on a due run.
pub(crate) async fn claim(
    pool: &PgPool,
    name: &str,
    expected: Option<Timestamp>,
    next: Option<Timestamp>,
) -> Result<bool> {
    let done = sqlx::query(
        "UPDATE schedules SET next_run_at = $3 WHERE name = $1 AND next_run_at IS NOT DISTINCT FROM $2",
    )
    .bind(name)
    .bind(expected.map(to_db))
    .bind(next.map(to_db))
    .execute(pool)
    .await?;
    Ok(done.rows_affected() == 1)
}

pub(crate) async fn set_next(pool: &PgPool, name: &str, next: Option<Timestamp>) -> Result<()> {
    sqlx::query("UPDATE schedules SET next_run_at = $2 WHERE name = $1")
        .bind(name)
        .bind(next.map(to_db))
        .execute(pool)
        .await?;
    Ok(())
}

pub(crate) async fn finish(pool: &PgPool, name: &str, at: Timestamp, result: &str) -> Result<()> {
    sqlx::query("UPDATE schedules SET last_run_at = $2, last_result = $3 WHERE name = $1")
        .bind(name)
        .bind(to_db(at))
        .bind(result)
        .execute(pool)
        .await?;
    Ok(())
}

pub(crate) async fn note_result(pool: &PgPool, name: &str, result: &str) -> Result<()> {
    sqlx::query("UPDATE schedules SET last_result = $2 WHERE name = $1")
        .bind(name)
        .bind(result)
        .execute(pool)
        .await?;
    Ok(())
}

#[cfg(test)]
mod tests;

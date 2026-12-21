use std::time::Duration;

use pretty_assertions::assert_eq;
use serde_json::json;
use server_common::config::{DigestSchedule, ScheduleOverride, ServerConfig};
use server_db::to_db;

use super::{BACKUP_JOB, Misfire, REPORT_MORNING_JOB, REPORT_WEEKLY_JOB, ScheduleRow, build_specs};
use crate::cron::CronSchedule;

fn names(config: &ServerConfig) -> Vec<String> {
    build_specs(config)
        .expect("specs")
        .into_iter()
        .map(|spec| spec.name)
        .collect()
}

#[test]
fn the_default_jobs_are_the_ones_of_the_spec() {
    let specs = build_specs(&ServerConfig::default()).expect("specs");
    let by_name = |name: &str| specs.iter().find(|spec| spec.name == name).expect("a job");
    assert_eq!(
        names(&ServerConfig::default()),
        [
            "reconcile",
            "rollups",
            "hot",
            "topics",
            "backup",
            "backup_check",
            "retention",
            "secrets_check",
            "markdown_export",
            "report_morning",
            "report_weekly",
            "golden",
            "digest.weekly"
        ]
    );
    assert_eq!(by_name("reconcile").misfire, Misfire::Skip);
    assert_eq!(by_name("rollups").misfire, Misfire::Skip);
    assert_eq!(by_name("hot").cron, "0 15 */6 * * *");
    assert_eq!(by_name("topics").cron, "0 0 2 * * *");
    assert_eq!(by_name("topics").misfire, Misfire::RunOnce);
    assert_eq!(by_name(BACKUP_JOB).cron, "0 0 3 * * *");
    assert_eq!(by_name(BACKUP_JOB).payload, json!({ "kind": "backup" }));
    assert_eq!(by_name("retention").cron, "0 40 3 * * *");
    assert_eq!(by_name("retention").payload, json!({ "kind": "retention" }));
    assert!(!by_name("markdown_export").enabled);
    assert_eq!(
        by_name("markdown_export").payload,
        json!({ "kind": "markdown_export" })
    );
    assert_eq!(by_name("backup_check").cron, "0 0 4 1 * *");
    assert_eq!(
        by_name("backup_check").payload,
        json!({ "kind": "backup_check" })
    );
    assert!(
        !by_name("golden").enabled,
        "the golden set waits for stage 5"
    );
    assert_eq!(by_name("golden").misfire, Misfire::Skip);
}

#[test]
fn the_reports_are_scheduled_with_a_catch_up_window_and_name_their_kind() {
    let specs = build_specs(&ServerConfig::default()).expect("specs");
    let by_name = |name: &str| specs.iter().find(|spec| spec.name == name).expect("a job");
    let morning = by_name(REPORT_MORNING_JOB);
    assert_eq!(morning.cron, "0 0 8 * * *");
    assert!(morning.enabled);
    assert_eq!(morning.misfire, Misfire::RunOnce);
    assert_eq!(morning.max_catchup, Some(Duration::from_secs(12 * 3600)));
    assert_eq!(
        morning.payload,
        json!({ "kind": "report", "report": "morning" })
    );
    let weekly = by_name(REPORT_WEEKLY_JOB);
    assert_eq!(weekly.cron, "0 0 9 * * 1");
    assert!(weekly.enabled);
    assert_eq!(weekly.misfire, Misfire::RunOnce);
    assert_eq!(weekly.max_catchup, Some(Duration::from_secs(2 * 24 * 3600)));
    assert_eq!(
        weekly.payload,
        json!({ "kind": "report", "report": "weekly" })
    );
}

#[test]
fn a_report_may_be_moved_or_switched_off_by_an_override() {
    let config = ServerConfig {
        schedules: vec![
            ScheduleOverride {
                name: REPORT_MORNING_JOB.into(),
                cron: Some("0 30 7 * * *".into()),
                enabled: None,
            },
            ScheduleOverride {
                name: REPORT_WEEKLY_JOB.into(),
                cron: None,
                enabled: Some(false),
            },
        ],
        ..ServerConfig::default()
    };
    let specs = build_specs(&config).expect("specs");
    let by_name = |name: &str| specs.iter().find(|spec| spec.name == name).expect("a job");
    assert_eq!(by_name(REPORT_MORNING_JOB).cron, "0 30 7 * * *");
    assert!(by_name(REPORT_MORNING_JOB).enabled);
    assert!(!by_name(REPORT_WEEKLY_JOB).enabled);
}

#[test]
fn period_jobs_name_the_subject_they_publish() {
    let specs = build_specs(&ServerConfig::default()).expect("specs");
    let reconcile = specs
        .iter()
        .find(|spec| spec.name == "reconcile")
        .expect("a job");
    assert_eq!(
        reconcile.payload,
        json!({ "kind": "period", "subject": "job.reconcile" })
    );
}

#[test]
fn the_weekly_digest_may_be_caught_up_for_three_days() {
    let specs = build_specs(&ServerConfig::default()).expect("specs");
    let digest = specs
        .iter()
        .find(|spec| spec.name == "digest.weekly")
        .expect("a job");
    assert_eq!(digest.misfire, Misfire::RunOnce);
    assert_eq!(digest.max_catchup, Some(Duration::from_secs(3 * 24 * 3600)));
    assert_eq!(digest.cron, "0 0 10 * * Sun");
    assert_eq!(digest.payload["period_days"], 7);
}

#[test]
fn every_digest_schedule_becomes_a_job_and_nameless_ones_are_dropped() {
    let mut config = ServerConfig::default();
    config.digest.schedule = vec![
        DigestSchedule {
            name: "daily".into(),
            cron: "0 0 8 * * *".into(),
            period_days: 1,
            ..DigestSchedule::default()
        },
        DigestSchedule {
            name: "  ".into(),
            ..DigestSchedule::default()
        },
        DigestSchedule {
            name: "tagged".into(),
            chats_tags: vec!["banks".into()],
            target: "@x".into(),
            enabled: false,
            ..DigestSchedule::default()
        },
    ];
    let specs = build_specs(&config).expect("specs");
    let digests: Vec<_> = specs
        .iter()
        .filter(|spec| spec.name.starts_with("digest."))
        .collect();
    assert_eq!(digests.len(), 2);
    assert_eq!(digests[0].payload["period_days"], 1);
    assert_eq!(digests[1].payload["chat_tags"], json!(["banks"]));
    assert_eq!(digests[1].payload["target"], "@x");
    assert!(!digests[1].enabled);
}

#[test]
fn a_zero_period_is_raised_to_one_day() {
    let mut config = ServerConfig::default();
    config.digest.schedule[0].period_days = 0;
    let specs = build_specs(&config).expect("specs");
    assert_eq!(specs.last().expect("a job").payload["period_days"], 1);
}

#[test]
fn overrides_change_the_time_and_the_switch_of_a_known_job() {
    let config = ServerConfig {
        schedules: vec![
            ScheduleOverride {
                name: "backup".into(),
                cron: Some("0 30 4 * * *".into()),
                enabled: None,
            },
            ScheduleOverride {
                name: "golden".into(),
                cron: None,
                enabled: Some(true),
            },
            ScheduleOverride {
                name: "digest.weekly".into(),
                cron: None,
                enabled: Some(false),
            },
        ],
        ..ServerConfig::default()
    };
    let specs = build_specs(&config).expect("specs");
    let by_name = |name: &str| specs.iter().find(|spec| spec.name == name).expect("a job");
    assert_eq!(by_name("backup").cron, "0 30 4 * * *");
    assert!(by_name("backup").enabled);
    assert!(by_name("golden").enabled);
    assert!(!by_name("digest.weekly").enabled);
}

#[test]
fn an_override_of_an_unknown_job_is_ignored() {
    let config = ServerConfig {
        schedules: vec![ScheduleOverride {
            name: "nope".into(),
            cron: Some("* * * * * *".into()),
            enabled: Some(true),
        }],
        ..ServerConfig::default()
    };
    assert_eq!(names(&config), names(&ServerConfig::default()));
}

#[test]
fn a_cron_expression_that_does_not_parse_is_an_error_naming_the_job() {
    let config = ServerConfig {
        schedules: vec![ScheduleOverride {
            name: "hot".into(),
            cron: Some("every day".into()),
            enabled: None,
        }],
        ..ServerConfig::default()
    };
    let error = build_specs(&config).expect_err("an error");
    assert!(error.to_string().contains("hot"));
}

#[test]
fn every_default_expression_parses() {
    for spec in build_specs(&ServerConfig::default()).expect("specs") {
        assert!(spec.cron.parse::<CronSchedule>().is_ok(), "{}", spec.name);
    }
}

#[test]
fn misfire_words_round_trip_and_unknown_words_skip() {
    for policy in [Misfire::RunOnce, Misfire::Skip, Misfire::RunAll] {
        assert_eq!(Misfire::parse(policy.as_str()), policy);
    }
    assert_eq!(Misfire::parse("mystery"), Misfire::Skip);
}

fn row() -> ScheduleRow {
    let at = "2026-12-20T13:00:00Z".parse().expect("an instant");
    ScheduleRow {
        name: "topics".into(),
        cron: "0 0 2 * * *".into(),
        tz: "America/Montevideo".into(),
        enabled: true,
        misfire: "run_once".into(),
        max_catchup_s: Some(86_400),
        payload: json!({}),
        last_run_at: Some(to_db(at)),
        next_run_at: None,
        last_result: Some("ok".into()),
    }
}

#[test]
fn a_row_exposes_its_policy_window_and_view() {
    let row = row();
    assert_eq!(row.misfire(), Misfire::RunOnce);
    assert_eq!(row.max_catchup(), Some(Duration::from_secs(86_400)));
    assert!(row.cron().is_some());
    let view = row.view();
    assert_eq!(view.name, "topics");
    assert_eq!(view.timezone, "America/Montevideo");
    assert_eq!(view.last_result.as_deref(), Some("ok"));
    assert!(view.next_run_at.is_none());
    assert!(view.last_run_at.is_some());
}

#[test]
fn a_row_with_a_broken_zone_or_expression_degrades_instead_of_failing() {
    let mut row = row();
    row.tz = "Mars/Olympus".into();
    row.cron = "nonsense".into();
    row.max_catchup_s = Some(-5);
    let fallback = jiff::tz::TimeZone::UTC;
    assert_eq!(row.zone(&fallback), fallback);
    assert!(row.cron().is_none());
    assert_eq!(row.max_catchup(), None);
}

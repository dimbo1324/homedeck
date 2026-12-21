use std::collections::BTreeSet;

use pretty_assertions::assert_eq;
use proptest::prelude::*;
use serde_json::Value;
use server_common::api::{
    AliasSpending, BackupFigure, ChainFigure, ChainState, CollectedFigure, DiskForecast,
    FailureFigure, FailureStat, Finding, GrowthLine, ModelUse, ModelWeek, NameCount, NextJob,
    ProcessSpeed, QueueDepth, RestoreFigure, ServiceHealth, SpendingReport, SpendingStatus,
    SpendingWeek, UsageRanking, UsageRow, VolumeFigure,
};

use super::*;

fn now() -> Timestamp {
    "2026-12-21T08:00:00Z".parse().expect("an instant")
}

fn morning_report() -> MorningReport {
    MorningReport {
        at: now(),
        verdict: Verdict::Look,
        reasons: vec![Finding::new("disk_low", Some("archive"), Some(8.5))],
        services: vec![ServiceHealth {
            service: "indexer".into(),
            last_heartbeat: Some(now()),
            state: "up".into(),
        }],
        volumes: vec![VolumeFigure {
            volume: "archive".into(),
            roles: vec!["archive".into()],
            total_bytes: 100,
            free_bytes: 8,
            free_percent: 8.0,
        }],
        backup: BackupFigure {
            last_at: Some(now()),
            last_bytes: Some(10),
            last_result: Some("ok".into()),
            kept: 3,
        },
        restore_check: RestoreFigure {
            last_at: Some(now()),
            ok: Some(true),
        },
        failures: FailureFigure {
            failed_jobs: 1,
            alerts: vec![NameCount {
                name: "disk_low".into(),
                count: 2,
            }],
            processes: vec![NameCount {
                name: "tools.call".into(),
                count: 5,
            }],
        },
        queues: vec![QueueDepth {
            stream: "EVENTS".into(),
            consumer: "indexer".into(),
            pending: 3,
            ack_pending: 1,
            redelivered: 0,
        }],
        collected: CollectedFigure {
            messages: 120,
            chats: 4,
        },
        models_known: true,
        models: vec![UsageRow {
            provider: "cloud".into(),
            model_group: "smart-cloud".into(),
            requests: 10,
            prompt_tokens: 100,
            completion_tokens: 50,
            failures: 1,
        }],
        spending: Some(SpendingReport {
            at: now(),
            day: "2026-12-21".into(),
            zone: "utc".into(),
            warn_percent: 80,
            aliases: vec![AliasSpending {
                alias: "smart".into(),
                paid: true,
                limit: Some(1000),
                tokens_in: 700,
                tokens_out: 150,
                calls: 9,
                estimated_calls: 1,
                estimated_tokens: 40,
                percent: Some(85.0),
                status: SpendingStatus::Warning,
                refused: 0,
                models: vec![ModelUse {
                    model: "gemini-test".into(),
                    calls: 9,
                    tokens: 850,
                }],
            }],
            chains: vec![ChainFigure {
                alias: "smart".into(),
                state: ChainState::Degraded,
                clean: 7,
                degraded: 2,
                exhausted: 0,
            }],
        }),
        next_jobs: vec![NextJob {
            name: "backup".into(),
            at: now(),
        }],
    }
}

fn weekly_report() -> WeeklyReport {
    let stat = FailureStat {
        process: "tools.call".into(),
        error: "timeout".into(),
        count: 3,
        runs: 30,
        percent: 10.0,
    };
    let speed = ProcessSpeed {
        process: "tools.call".into(),
        label: "tool=search".into(),
        runs: 30,
        p50_ms: 100,
        p95_ms: 900,
        previous_p95_ms: Some(300),
        ratio: Some(3.0),
    };
    let ranking = UsageRanking {
        most: vec![NameCount {
            name: "search".into(),
            count: 4,
        }],
        never: vec!["trends".into()],
        idle: vec!["stats".into()],
    };
    WeeklyReport {
        at: now(),
        week_from: now(),
        week_to: now(),
        history_days: 12,
        enough_history: true,
        slowest: vec![speed.clone()],
        slower: vec![speed],
        failures: vec![stat.clone()],
        new_failures: vec![stat],
        tools: ranking.clone(),
        commands: ranking.clone(),
        presets: ranking,
        models: vec![ModelWeek {
            alias: "smart-cloud".into(),
            calls: 20,
            failed: 1,
            fallbacks: 2,
            tokens_in: 1000,
            tokens_out: 500,
            p50_ms: 800,
            p95_ms: 3000,
            previous_tokens: Some(900),
        }],
        ratings: server_common::api::RatingsWeek::default(),
        spending: vec![SpendingWeek {
            alias: "smart".into(),
            tokens: 4000,
            days_warned: 2,
            days_at_limit: 1,
            refused: 3,
            degraded: 5,
            exhausted: 1,
        }],
        growth: vec![GrowthLine {
            subject: "database".into(),
            current: 1000,
            previous: Some(800),
            change_percent: Some(25.0),
        }],
        disk_forecasts: vec![DiskForecast {
            volume: "archive".into(),
            free_bytes: 700,
            lost_per_day: 100,
            days_left: Some(7),
        }],
        observations: vec![Finding::new(
            "process_slower",
            Some("tools.call"),
            Some(3.0),
        )],
    }
}

fn keys(value: &Value, found: &mut BTreeSet<String>) {
    match value {
        Value::Object(map) => {
            for (key, inner) in map {
                found.insert(key.clone());
                keys(inner, found);
            }
        }
        Value::Array(items) => items.iter().for_each(|item| keys(item, found)),
        _ => {}
    }
}

#[test]
fn the_day_of_an_instant_is_its_utc_date() {
    for (instant, day) in [
        ("1970-01-01T00:00:00Z", "1970-01-01"),
        ("2026-12-21T00:00:00Z", "2026-12-21"),
        ("2026-12-21T23:59:59Z", "2026-12-21"),
        ("2026-12-21T01:00:00+03:00", "2026-12-20"),
        ("2027-01-01T00:00:00Z", "2027-01-01"),
        ("2028-02-29T12:00:00Z", "2028-02-29"),
    ] {
        let at: Timestamp = instant.parse().expect("an instant");
        assert_eq!(utc_day(at), day, "{instant}");
    }
}

#[test]
fn an_error_says_where_it_came_from() {
    assert_eq!(
        ReportError::Source("status: unreachable".into()).to_string(),
        "status: unreachable"
    );
    assert_eq!(
        ReportError::Db(server_db::DbError::Invalid("a payload".into())).to_string(),
        "database: invalid data: a payload"
    );
    assert_eq!(
        ReportError::Bus(CommonError::Bus("no acknowledgement".into())).to_string(),
        "bus: bus: no acknowledgement"
    );
    assert!(
        ReportError::Sql(sqlx::Error::RowNotFound)
            .to_string()
            .starts_with("database: ")
    );
}

#[test]
fn the_errors_of_the_layers_below_convert_without_a_wrapper_of_ours() {
    let from_db: ReportError = server_db::DbError::NotFound("a row".into()).into();
    assert!(matches!(from_db, ReportError::Db(_)));
    let from_sql: ReportError = sqlx::Error::PoolClosed.into();
    assert!(matches!(from_sql, ReportError::Sql(_)));
    let from_bus: ReportError = CommonError::Bus("down".into()).into();
    assert!(matches!(from_bus, ReportError::Bus(_)));
}

#[test]
fn a_kept_report_reads_back_as_it_was_written() {
    let morning = serde_json::to_value(morning_report()).expect("a value");
    let back: MorningReport = serde_json::from_value(morning.clone()).expect("a report");
    assert_eq!(serde_json::to_value(back).expect("a value"), morning);

    let weekly = serde_json::to_value(weekly_report()).expect("a value");
    let back: WeeklyReport = serde_json::from_value(weekly.clone()).expect("a report");
    assert_eq!(serde_json::to_value(back).expect("a value"), weekly);
}

#[test]
fn no_field_of_a_report_can_hold_what_a_person_wrote() {
    let mut found = BTreeSet::new();
    keys(
        &serde_json::to_value(morning_report()).expect("a value"),
        &mut found,
    );
    keys(
        &serde_json::to_value(weekly_report()).expect("a value"),
        &mut found,
    );
    for forbidden in [
        "text",
        "message",
        "title",
        "username",
        "first_name",
        "last_name",
        "phone",
        "chat",
        "chat_id",
        "chat_title",
        "sender",
        "sender_id",
        "msg_id",
        "hash",
        "invite",
        "token",
        "password",
        "path",
        "url",
    ] {
        assert!(
            !found.contains(forbidden),
            "a report has a field `{forbidden}`"
        );
    }
}

#[test]
fn a_scheduled_report_is_announced_under_the_code_the_bot_listens_for() {
    assert_eq!(ReportKind::Morning.alert_code(), "report_morning");
    assert_eq!(ReportKind::Weekly.alert_code(), "report_weekly");
    assert_eq!(ReportKind::parse("morning"), Some(ReportKind::Morning));
    assert_eq!(ReportKind::parse("weekly"), Some(ReportKind::Weekly));
    assert_eq!(ReportKind::parse("daily"), None);
}

proptest! {
    #[test]
    fn a_day_always_has_ten_characters_and_sorts_like_the_instant(
        first in -2_000_000_000i64..4_000_000_000,
        second in -2_000_000_000i64..4_000_000_000,
    ) {
        let (low, high) = if first <= second { (first, second) } else { (second, first) };
        let a = utc_day(Timestamp::from_second(low).expect("an instant"));
        let b = utc_day(Timestamp::from_second(high).expect("an instant"));
        prop_assert_eq!(a.len(), 10);
        prop_assert_eq!(b.len(), 10);
        prop_assert!(a <= b);
    }
}

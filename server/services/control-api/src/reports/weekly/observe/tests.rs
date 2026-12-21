use jiff::Timestamp;
use pretty_assertions::assert_eq;
use proptest::prelude::*;
use server_common::api::{
    DiskForecast, FailureStat, GrowthLine, ModelWeek, NameCount, ProcessSpeed, RatingsWeek,
    UsageRanking,
};

use super::*;
use crate::reports::weekly::ratings::share;

fn now() -> Timestamp {
    "2026-12-21T09:00:00Z".parse().expect("an instant")
}

fn quiet() -> WeeklyReport {
    WeeklyReport {
        at: now(),
        week_from: now(),
        week_to: now(),
        history_days: 20,
        enough_history: true,
        slowest: Vec::new(),
        slower: Vec::new(),
        failures: Vec::new(),
        new_failures: Vec::new(),
        tools: UsageRanking::default(),
        commands: UsageRanking::default(),
        presets: UsageRanking::default(),
        models: Vec::new(),
        ratings: RatingsWeek::default(),
        spending: Vec::new(),
        growth: Vec::new(),
        disk_forecasts: Vec::new(),
        observations: Vec::new(),
    }
}

fn failure(process: &str, count: i64, percent: f64) -> FailureStat {
    FailureStat {
        process: process.to_string(),
        error: "timeout".to_string(),
        count,
        runs: 100,
        percent,
    }
}

fn speed(process: &str, p95_ms: u64, ratio: Option<f64>) -> ProcessSpeed {
    ProcessSpeed {
        process: process.to_string(),
        label: String::new(),
        runs: 50,
        p50_ms: p95_ms / 2,
        p95_ms,
        previous_p95_ms: None,
        ratio,
    }
}

fn model(
    alias: &str,
    calls: i64,
    failed: i64,
    fallbacks: i64,
    tokens: i64,
    previous: Option<i64>,
) -> ModelWeek {
    ModelWeek {
        alias: alias.to_string(),
        calls,
        failed,
        fallbacks,
        tokens_in: tokens / 2,
        tokens_out: tokens - tokens / 2,
        p50_ms: 100,
        p95_ms: 200,
        previous_tokens: previous,
    }
}

fn growth(subject: &str, previous: Option<i64>, percent: Option<f64>) -> GrowthLine {
    GrowthLine {
        subject: subject.to_string(),
        current: 1000,
        previous,
        change_percent: percent,
    }
}

fn forecast(volume: &str, days_left: Option<u32>) -> DiskForecast {
    DiskForecast {
        volume: volume.to_string(),
        free_bytes: 1000,
        lost_per_day: 10,
        days_left,
    }
}

fn codes(findings: &[Finding]) -> Vec<&str> {
    findings
        .iter()
        .map(|finding| finding.code.as_str())
        .collect()
}

#[test]
fn a_quiet_week_has_nothing_to_observe() {
    assert_eq!(observe(&quiet()), Vec::<Finding>::new());
}

#[test]
fn too_little_history_is_said_first_with_the_days_there_are() {
    let mut report = quiet();
    report.enough_history = false;
    report.history_days = 4;
    assert_eq!(
        observe(&report),
        vec![Finding::new(code::TOO_LITTLE_HISTORY, None, Some(4.0))]
    );
}

#[test]
fn a_process_failing_a_tenth_of_its_runs_three_times_or_more_is_named() {
    for (count, percent, named) in [
        (3, 10.0, true),
        (50, 99.0, true),
        (2, 80.0, false),
        (3, 9.9, false),
    ] {
        let mut report = quiet();
        report.failures = vec![failure("tools.call", count, percent)];
        let found = observe(&report);
        if named {
            assert_eq!(
                found,
                vec![Finding::new(
                    code::PROCESS_FAILING,
                    Some("tools.call"),
                    Some(percent)
                )],
                "{count} {percent}"
            );
        } else {
            assert!(found.is_empty(), "{count} {percent}: {found:?}");
        }
    }
}

#[test]
fn a_new_failure_is_named_with_its_count() {
    let mut report = quiet();
    report.new_failures = vec![failure("llm.chat", 4, 1.0)];
    assert_eq!(
        observe(&report),
        vec![Finding::new(code::FAILURE_NEW, Some("llm.chat"), Some(4.0))]
    );
}

#[test]
fn a_slower_process_carries_its_ratio() {
    let mut report = quiet();
    report.slower = vec![speed("tools.call", 900, Some(2.5))];
    assert_eq!(
        observe(&report),
        vec![Finding::new(
            code::PROCESS_SLOWER,
            Some("tools.call"),
            Some(2.5)
        )]
    );
}

#[test]
fn only_what_the_owner_waits_for_is_slow_at_thirty_seconds() {
    let mut report = quiet();
    report.slowest = vec![
        speed("tools.call", 30_000, None),
        speed("http.request", 29_999, None),
        speed("bot.command", 45_000, None),
        speed("agent.answer", 61_000, None),
        speed("collector.part", 600_000, None),
        speed("control.backup", 900_000, None),
    ];
    assert_eq!(
        observe(&report),
        vec![
            Finding::new(code::PROCESS_SLOW, Some("tools.call"), Some(30.0)),
            Finding::new(code::PROCESS_SLOW, Some("bot.command"), Some(45.0)),
            Finding::new(code::PROCESS_SLOW, Some("agent.answer"), Some(61.0)),
        ]
    );
}

#[test]
fn tools_commands_and_presets_that_were_not_used_are_named() {
    let mut report = quiet();
    report.tools.idle = vec!["get_stats".to_string()];
    report.commands.idle = vec!["status".to_string()];
    report.presets.never = vec!["trends".to_string()];
    report.presets.idle = vec!["topics".to_string()];
    report.presets.most = vec![NameCount {
        name: "week_report".to_string(),
        count: 4,
    }];
    assert_eq!(
        observe(&report),
        vec![
            Finding::new(code::TOOL_UNUSED, Some("get_stats"), None),
            Finding::new(code::COMMAND_UNUSED, Some("status"), None),
            Finding::new(code::PRESET_UNUSED, Some("trends"), None),
        ]
    );
}

#[test]
fn a_preset_is_not_called_unused_before_there_is_history_to_say_so() {
    let mut report = quiet();
    report.enough_history = false;
    report.presets.never = vec!["trends".to_string()];
    assert_eq!(codes(&observe(&report)), [code::TOO_LITTLE_HISTORY]);
}

#[test]
fn a_model_answered_by_a_fallback_a_fifth_of_the_time_is_named() {
    for (calls, failed, fallbacks, named) in [
        (20, 0, 4, true),
        (12, 2, 2, true),
        (20, 0, 3, false),
        (10, 2, 8, false),
        (9, 0, 9, false),
    ] {
        let mut report = quiet();
        report.models = vec![model("smart-cloud", calls, failed, fallbacks, 0, None)];
        let found = observe(&report);
        if named {
            let answered = (calls - failed) as f64;
            assert_eq!(
                found,
                vec![Finding::new(
                    code::FALLBACKS_HIGH,
                    Some("smart-cloud"),
                    Some(fallbacks as f64 * 100.0 / answered)
                )],
                "{calls} {failed} {fallbacks}"
            );
        } else {
            assert!(found.is_empty(), "{calls} {failed} {fallbacks}: {found:?}");
        }
    }
}

#[test]
fn a_model_using_half_as_many_tokens_again_is_named_when_the_week_is_big_enough() {
    for (tokens, previous, named) in [
        (150_000, Some(100_000), true),
        (149_999, Some(100_000), false),
        (49_999, Some(10_000), false),
        (60_000, Some(0), false),
        (60_000, None, false),
        (50_000, Some(10_000), true),
    ] {
        let mut report = quiet();
        report.models = vec![model("smart-cloud", 5, 0, 0, tokens, previous)];
        let found = observe(&report);
        if named {
            let previous = previous.expect("a previous week") as f64;
            assert_eq!(
                found,
                vec![Finding::new(
                    code::TOKENS_UP,
                    Some("smart-cloud"),
                    Some((tokens as f64 - previous) * 100.0 / previous)
                )],
                "{tokens} {previous:?}"
            );
        } else {
            assert!(found.is_empty(), "{tokens} {previous:?}: {found:?}");
        }
    }
}

#[test]
fn a_disk_that_fills_within_thirty_days_is_named_even_without_history() {
    let mut report = quiet();
    report.enough_history = false;
    report.disk_forecasts = vec![
        forecast("archive", Some(30)),
        forecast("backups", Some(31)),
        forecast("models", None),
        forecast("config", Some(0)),
    ];
    assert_eq!(
        observe(&report),
        vec![
            Finding::new(code::TOO_LITTLE_HISTORY, None, Some(20.0)),
            Finding::new(code::DISK_FULL_SOON, Some("archive"), Some(30.0)),
            Finding::new(code::DISK_FULL_SOON, Some("config"), Some(0.0)),
        ]
    );
}

#[test]
fn growth_of_the_database_and_the_backups_by_a_quarter_is_named() {
    let mut report = quiet();
    report.growth = vec![
        growth("database", Some(800), Some(25.0)),
        growth("backups", Some(800), Some(24.9)),
        growth("archive", Some(100), Some(400.0)),
        growth("messages_per_week", Some(500), Some(10.0)),
    ];
    assert_eq!(
        observe(&report),
        vec![Finding::new(code::DATABASE_GROWING, None, Some(25.0))]
    );
    report.growth = vec![growth("backups", Some(100), Some(80.0))];
    assert_eq!(
        observe(&report),
        vec![Finding::new(code::BACKUPS_GROWING, None, Some(80.0))]
    );
}

#[test]
fn a_drop_of_half_the_messages_is_named_only_from_a_hundred_a_week() {
    for (previous, percent, named) in [
        (Some(100), -50.0, true),
        (Some(1000), -80.0, true),
        (Some(99), -90.0, false),
        (Some(1000), -49.9, false),
        (None, -90.0, false),
    ] {
        let mut report = quiet();
        report.growth = vec![growth("messages_per_week", previous, Some(percent))];
        let found = observe(&report);
        if named {
            assert_eq!(
                found,
                vec![Finding::new(code::MESSAGES_DROPPED, None, Some(percent))],
                "{previous:?} {percent}"
            );
        } else {
            assert!(found.is_empty(), "{previous:?} {percent}: {found:?}");
        }
    }
}

#[test]
fn a_growth_line_without_a_change_is_skipped() {
    let mut report = quiet();
    report.growth = vec![growth("database", None, None)];
    assert!(observe(&report).is_empty());
}

#[test]
fn growth_is_not_judged_without_enough_history() {
    let mut report = quiet();
    report.enough_history = false;
    report.growth = vec![
        growth("database", Some(100), Some(400.0)),
        growth("backups", Some(100), Some(400.0)),
        growth("messages_per_week", Some(1000), Some(-90.0)),
    ];
    report.models = vec![model("smart-cloud", 5, 0, 0, 200_000, Some(10_000))];
    assert_eq!(codes(&observe(&report)), [code::TOO_LITTLE_HISTORY]);
}

#[test]
fn observations_come_in_a_fixed_order() {
    let mut report = quiet();
    report.enough_history = false;
    report.failures = vec![failure("tools.call", 9, 50.0)];
    report.new_failures = vec![failure("llm.chat", 4, 5.0)];
    report.slower = vec![speed("bot.command", 40_000, Some(3.0))];
    report.slowest = vec![speed("bot.command", 40_000, Some(3.0))];
    report.tools.idle = vec!["t".to_string()];
    report.commands.idle = vec!["c".to_string()];
    report.models = vec![model("smart-cloud", 20, 0, 10, 0, None)];
    report.disk_forecasts = vec![forecast("archive", Some(3))];
    assert_eq!(
        codes(&observe(&report)),
        [
            code::TOO_LITTLE_HISTORY,
            code::PROCESS_FAILING,
            code::FAILURE_NEW,
            code::PROCESS_SLOWER,
            code::PROCESS_SLOW,
            code::TOOL_UNUSED,
            code::COMMAND_UNUSED,
            code::FALLBACKS_HIGH,
            code::DISK_FULL_SOON,
        ]
    );
}

proptest! {
    #[test]
    fn without_history_only_the_history_free_observations_appear(
        percent in -100.0f64..500.0,
        tokens in 0i64..1_000_000,
        previous in proptest::option::of(0i64..1_000_000),
        days_left in proptest::option::of(0u32..100),
    ) {
        let mut report = quiet();
        report.enough_history = false;
        report.presets.never = vec!["p".to_string()];
        report.growth = vec![
            growth("database", Some(1), Some(percent)),
            growth("backups", Some(1), Some(percent)),
            growth("messages_per_week", Some(1000), Some(percent)),
        ];
        report.models = vec![model("m", 5, 0, 0, tokens, previous)];
        report.disk_forecasts = vec![forecast("v", days_left)];
        for finding in observe(&report) {
            prop_assert!(
                [code::TOO_LITTLE_HISTORY, code::DISK_FULL_SOON].contains(&finding.code.as_str()),
                "{}",
                finding.code
            );
        }
    }

    #[test]
    fn a_disk_is_named_exactly_when_the_days_left_are_known_and_at_most_thirty(
        days_left in proptest::option::of(0u32..200),
    ) {
        let mut report = quiet();
        report.disk_forecasts = vec![forecast("v", days_left)];
        let named = !observe(&report).is_empty();
        prop_assert_eq!(named, days_left.is_some_and(|days| days <= 30));
    }

    #[test]
    fn every_finding_value_is_a_finite_number(
        percent in 0.0f64..1000.0,
        count in 0i64..1000,
        ratio in proptest::option::of(1.0f64..100.0),
    ) {
        let mut report = quiet();
        report.failures = vec![failure("tools.call", count, percent)];
        report.slower = vec![speed("tools.call", 1000, ratio)];
        for finding in observe(&report) {
            prop_assert!(finding.value.is_none_or(f64::is_finite));
        }
    }
}

fn rated(up: i64, down: i64, previous_up: i64, previous_down: i64) -> WeeklyReport {
    WeeklyReport {
        ratings: RatingsWeek {
            up,
            down,
            good_percent: share(up, down),
            previous_up,
            previous_down,
            previous_good_percent: share(previous_up, previous_down),
            ..RatingsWeek::default()
        },
        ..quiet()
    }
}

fn worse(report: &WeeklyReport) -> Option<f64> {
    observe(report)
        .into_iter()
        .find(|finding| finding.code == code::ANSWERS_RATED_WORSE)
        .and_then(|finding| finding.value)
}

#[test]
fn a_fall_in_the_good_share_is_named_with_its_size_in_points() {
    assert_eq!(worse(&rated(5, 5, 9, 1)), Some(40.0));
}

#[test]
fn a_small_fall_or_a_rise_is_not_worth_a_line() {
    assert_eq!(worse(&rated(8, 2, 9, 1)), None);
    assert_eq!(worse(&rated(9, 1, 5, 5)), None);
}

#[test]
fn too_few_ratings_in_either_week_say_nothing() {
    assert_eq!(worse(&rated(1, 3, 9, 1)), None);
    assert_eq!(worse(&rated(5, 5, 2, 0)), None);
    assert_eq!(worse(&rated(0, 0, 0, 0)), None);
}

fn week_of_spending(days_at_limit: u32) -> WeeklyReport {
    WeeklyReport {
        spending: vec![server_common::api::SpendingWeek {
            alias: "smart".to_string(),
            tokens: 5000,
            days_warned: 1,
            days_at_limit,
            refused: 4,
            degraded: 0,
            exhausted: 0,
        }],
        ..quiet()
    }
}

#[test]
fn a_limit_reached_on_three_days_of_the_week_is_named_with_the_count() {
    for (days, named) in [(0, false), (2, false), (3, true), (7, true)] {
        let found = observe(&week_of_spending(days));
        assert_eq!(
            codes(&found).contains(&code::LIMIT_HIT_OFTEN),
            named,
            "{days}"
        );
    }
    let found = observe(&week_of_spending(4));
    assert_eq!(found[0].subject.as_deref(), Some("smart"));
    assert_eq!(found[0].value, Some(4.0));
}

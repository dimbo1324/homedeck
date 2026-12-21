use std::collections::BTreeMap;

use pretty_assertions::assert_eq;
use proptest::prelude::*;
use serde_json::json;
use server_common::api::{ChainState, SpendingReport, SpendingStatus, VolumeFigure};
use server_db::to_db;

use super::*;

fn now() -> Timestamp {
    "2026-12-21T08:00:00Z".parse().expect("an instant")
}

fn ago(hours: i64) -> Timestamp {
    Timestamp::from_second(now().as_second() - hours * 3600).expect("an instant")
}

fn storage() -> StorageConfig {
    StorageConfig::default()
}

fn service(name: &str, state: &str) -> ServiceHealth {
    ServiceHealth {
        service: name.to_string(),
        last_heartbeat: Some(now()),
        state: state.to_string(),
    }
}

fn volume(name: &str, free_percent: f64) -> VolumeFigure {
    VolumeFigure {
        volume: name.to_string(),
        roles: vec![name.to_string()],
        total_bytes: 1000,
        free_bytes: (free_percent * 10.0) as u64,
        free_percent,
    }
}

fn queue(consumer: &str, pending: u64, ack_pending: u64) -> QueueDepth {
    QueueDepth {
        stream: "EVENTS".to_string(),
        consumer: consumer.to_string(),
        pending,
        ack_pending,
        redelivered: 0,
    }
}

fn usage(group: &str, requests: i64, failures: i64) -> UsageRow {
    UsageRow {
        provider: "cloud".to_string(),
        model_group: group.to_string(),
        requests,
        prompt_tokens: 10,
        completion_tokens: 10,
        failures,
    }
}

fn fine() -> MorningReport {
    MorningReport {
        at: now(),
        verdict: Verdict::Fine,
        reasons: Vec::new(),
        services: vec![service("indexer", "up"), service("agent", "up")],
        volumes: vec![volume("archive+backups", 50.0)],
        backup: BackupFigure {
            last_at: Some(ago(2)),
            last_bytes: Some(1000),
            last_result: Some("ok".to_string()),
            kept: 3,
        },
        restore_check: RestoreFigure {
            last_at: Some(ago(5 * 24)),
            ok: Some(true),
        },
        failures: FailureFigure::default(),
        queues: Vec::new(),
        collected: CollectedFigure {
            messages: 120,
            chats: 4,
        },
        models_known: true,
        models: Vec::new(),
        spending: None,
        next_jobs: Vec::new(),
    }
}

fn codes(findings: &[Finding]) -> Vec<&str> {
    findings
        .iter()
        .map(|finding| finding.code.as_str())
        .collect()
}

fn row(
    name: &str,
    enabled: bool,
    last: Option<Timestamp>,
    next: Option<Timestamp>,
    result: Option<&str>,
) -> ScheduleRow {
    ScheduleRow {
        name: name.to_string(),
        cron: "0 0 3 * * *".to_string(),
        tz: "UTC".to_string(),
        enabled,
        misfire: "run_once".to_string(),
        max_catchup_s: None,
        payload: json!({}),
        last_run_at: last.map(to_db),
        next_run_at: next.map(to_db),
        last_result: result.map(str::to_string),
    }
}

#[test]
fn a_system_with_nothing_to_report_is_fine() {
    let report = fine();
    let reasons = judge(&report, &storage(), true);
    assert!(reasons.is_empty(), "{reasons:?}");
    assert_eq!(verdict_of(&reasons), Verdict::Fine);
}

#[test]
fn any_reason_makes_the_verdict_look() {
    assert_eq!(verdict_of(&[]), Verdict::Fine);
    let one = [Finding::new(reason::JOBS_FAILED, None, Some(1.0))];
    assert_eq!(verdict_of(&one), Verdict::Look);
}

#[test]
fn only_a_service_that_is_down_is_a_reason_not_a_late_or_unknown_one() {
    let mut report = fine();
    report.services = vec![
        service("indexer", "down"),
        service("agent", "late"),
        service("bot", "unknown"),
        service("collector", "up"),
        service("analytics", "down"),
    ];
    assert_eq!(
        judge(&report, &storage(), true),
        vec![
            Finding::new(reason::SERVICE_DOWN, Some("indexer"), None),
            Finding::new(reason::SERVICE_DOWN, Some("analytics"), None),
        ]
    );
}

#[test]
fn a_volume_is_low_below_the_warning_threshold_and_critical_below_the_critical_one() {
    for (free, expected) in [
        (50.0, None),
        (10.0, None),
        (9.99, Some(reason::DISK_LOW)),
        (5.0, Some(reason::DISK_LOW)),
        (4.99, Some(reason::DISK_CRITICAL)),
        (0.0, Some(reason::DISK_CRITICAL)),
    ] {
        let mut report = fine();
        report.volumes = vec![volume("archive+backups", free)];
        let found = judge(&report, &storage(), true);
        match expected {
            None => assert!(found.is_empty(), "{free}: {found:?}"),
            Some(code) => assert_eq!(
                found,
                vec![Finding::new(code, Some("archive+backups"), Some(free))],
                "{free}"
            ),
        }
    }
}

#[test]
fn the_configured_thresholds_decide_what_is_low() {
    let custom = StorageConfig {
        warn_free_percent: 30.0,
        critical_free_percent: 15.0,
    };
    let mut report = fine();
    report.volumes = vec![volume("a", 25.0), volume("b", 12.0), volume("c", 31.0)];
    assert_eq!(
        judge(&report, &custom, true),
        vec![
            Finding::new(reason::DISK_LOW, Some("a"), Some(25.0)),
            Finding::new(reason::DISK_CRITICAL, Some("b"), Some(12.0)),
        ]
    );
}

#[test]
fn a_missing_backup_is_a_reason_and_an_old_one_is_after_thirty_six_hours() {
    let mut report = fine();
    report.backup.last_at = None;
    assert_eq!(
        judge(&report, &storage(), true),
        vec![Finding::new(reason::BACKUP_MISSING, None, None)]
    );
    report.backup.last_at = Some(ago(36));
    assert!(judge(&report, &storage(), true).is_empty());
    report.backup.last_at = Some(ago(37));
    assert_eq!(
        judge(&report, &storage(), true),
        vec![Finding::new(reason::BACKUP_OLD, None, Some(37.0))]
    );
}

#[test]
fn a_failed_backup_and_a_failed_restore_check_are_each_a_reason() {
    let mut report = fine();
    report.backup.last_result = Some("failed".to_string());
    report.restore_check.ok = Some(false);
    assert_eq!(
        codes(&judge(&report, &storage(), true)),
        [reason::BACKUP_FAILED, reason::RESTORE_CHECK_FAILED]
    );
    report.restore_check.ok = None;
    report.backup.last_result = None;
    assert!(judge(&report, &storage(), true).is_empty());
}

#[test]
fn a_restore_check_is_old_after_forty_days() {
    let mut report = fine();
    report.restore_check.last_at = Some(ago(40 * 24));
    assert!(judge(&report, &storage(), true).is_empty());
    report.restore_check.last_at = Some(ago(41 * 24));
    assert_eq!(
        judge(&report, &storage(), true),
        vec![Finding::new(reason::RESTORE_CHECK_OLD, None, Some(41.0))]
    );
    report.restore_check.last_at = None;
    assert!(judge(&report, &storage(), true).is_empty());
}

#[test]
fn failed_jobs_are_a_reason_with_their_count() {
    let mut report = fine();
    report.failures.failed_jobs = 3;
    assert_eq!(
        judge(&report, &storage(), true),
        vec![Finding::new(reason::JOBS_FAILED, None, Some(3.0))]
    );
}

#[test]
fn a_process_failing_five_times_is_a_reason_and_four_is_not() {
    let mut report = fine();
    report.failures.processes = vec![
        NameCount {
            name: "tools.call".into(),
            count: 5,
        },
        NameCount {
            name: "llm.chat".into(),
            count: 4,
        },
    ];
    assert_eq!(
        judge(&report, &storage(), true),
        vec![Finding::new(
            reason::PROCESSES_FAILING,
            Some("tools.call"),
            Some(5.0)
        )]
    );
}

#[test]
fn a_queue_with_two_thousand_waiting_is_a_backlog() {
    let mut report = fine();
    report.queues = vec![queue("indexer", 1999, 0), queue("enricher", 2000, 5)];
    assert_eq!(
        judge(&report, &storage(), true),
        vec![Finding::new(
            reason::QUEUE_BACKLOG,
            Some("enricher"),
            Some(2000.0)
        )]
    );
}

#[test]
fn a_model_group_failing_a_fifth_of_five_or_more_requests_is_a_reason() {
    let mut report = fine();
    report.models = vec![
        usage("smart-cloud", 5, 1),
        usage("fast-cloud", 4, 4),
        usage("smart-local", 100, 19),
        usage("cheap", 0, 0),
    ];
    assert_eq!(
        judge(&report, &storage(), true),
        vec![Finding::new(
            reason::MODEL_FAILURES,
            Some("smart-cloud"),
            Some(20.0)
        )]
    );
}

#[test]
fn a_running_collector_that_stored_nothing_is_a_reason_only_while_it_runs() {
    let mut report = fine();
    report.collected.messages = 0;
    assert_eq!(
        judge(&report, &storage(), true),
        vec![Finding::new(reason::COLLECTION_STOPPED, None, None)]
    );
    assert!(judge(&report, &storage(), false).is_empty());
    report.collected.messages = 1;
    assert!(judge(&report, &storage(), true).is_empty());
}

#[test]
fn reasons_come_in_a_fixed_order_and_every_code_is_a_known_one() {
    let mut report = fine();
    report.services = vec![service("indexer", "down")];
    report.volumes = vec![volume("archive", 1.0)];
    report.backup.last_at = None;
    report.backup.last_result = Some("failed".into());
    report.failures.failed_jobs = 2;
    report.failures.processes = vec![NameCount {
        name: "tools.call".into(),
        count: 9,
    }];
    report.queues = vec![queue("indexer", 5000, 0)];
    report.models = vec![usage("smart-cloud", 10, 10)];
    report.collected.messages = 0;
    let found = judge(&report, &storage(), true);
    assert_eq!(
        codes(&found),
        [
            reason::SERVICE_DOWN,
            reason::DISK_CRITICAL,
            reason::BACKUP_MISSING,
            reason::BACKUP_FAILED,
            reason::JOBS_FAILED,
            reason::PROCESSES_FAILING,
            reason::QUEUE_BACKLOG,
            reason::MODEL_FAILURES,
            reason::COLLECTION_STOPPED,
        ]
    );
    assert_eq!(verdict_of(&found), Verdict::Look);
}

#[test]
fn only_queues_that_hold_something_are_reported() {
    let kept = busy(vec![
        queue("idle", 0, 0),
        queue("waiting", 3, 0),
        queue("working", 0, 2),
    ]);
    let names: Vec<&str> = kept.iter().map(|queue| queue.consumer.as_str()).collect();
    assert_eq!(names, ["waiting", "working"]);
}

#[test]
fn a_ranking_is_by_count_then_name_and_cut_to_the_size_asked() {
    let counts: BTreeMap<String, i64> = [("b", 5), ("a", 5), ("c", 9), ("d", 1)]
        .into_iter()
        .map(|(name, count)| (name.to_string(), count))
        .collect();
    let all = ranked(counts.clone(), usize::MAX);
    let order: Vec<(&str, i64)> = all
        .iter()
        .map(|entry| (entry.name.as_str(), entry.count))
        .collect();
    assert_eq!(order, [("c", 9), ("a", 5), ("b", 5), ("d", 1)]);
    assert_eq!(ranked(counts.clone(), 2).len(), 2);
    assert_eq!(ranked(counts, 0).len(), 0);
    assert!(ranked(BTreeMap::new(), 5).is_empty());
}

#[test]
fn a_job_result_is_failed_only_when_it_says_so() {
    for (text, word) in [
        ("failed: the dump stopped", "failed"),
        ("failed", "failed"),
        ("backup 2026-12-21T03-00-00Z: 3 volumes", "ok"),
        ("backup restored: 12 tables", "ok"),
        ("", "ok"),
    ] {
        assert_eq!(result_word(text), word, "{text}");
    }
}

#[test]
fn the_restore_check_comes_from_its_own_job_row() {
    let none = restore_figure(&[row("backup", true, Some(ago(1)), None, Some("ok"))]);
    assert!(none.last_at.is_none() && none.ok.is_none());

    let never = restore_figure(&[row(BACKUP_CHECK_JOB, true, None, None, Some("failed: x"))]);
    assert!(never.last_at.is_none() && never.ok.is_none());

    let good = restore_figure(&[row(
        BACKUP_CHECK_JOB,
        true,
        Some(ago(30)),
        None,
        Some("backup 2026-12-21T03-00-00Z restored: 14 tables, 900 rows"),
    )]);
    assert_eq!(good.last_at, Some(ago(30)));
    assert_eq!(good.ok, Some(true));

    let bad = restore_figure(&[row(
        BACKUP_CHECK_JOB,
        true,
        Some(ago(30)),
        None,
        Some("failed: the restore check failed: a table is empty"),
    )]);
    assert_eq!(bad.ok, Some(false));

    let unknown = restore_figure(&[row(BACKUP_CHECK_JOB, true, Some(ago(30)), None, None)]);
    assert_eq!(unknown.ok, None);
}

#[test]
fn the_next_jobs_skip_the_frequent_and_disabled_ones_and_come_earliest_first() {
    let at = |hours: i64| {
        Some(Timestamp::from_second(now().as_second() + hours * 3600).expect("an instant"))
    };
    let rows = vec![
        row("reconcile", true, None, at(1), None),
        row("rollups", true, None, at(1), None),
        row("hot", true, None, at(1), None),
        row("golden", false, None, at(2), None),
        row("topics", true, None, at(20), None),
        row("backup", true, None, at(19), None),
        row("report_morning", true, None, at(24), None),
        row("report_weekly", true, None, at(100), None),
        row("backup_check", true, None, at(200), None),
        row("digest.weekly", true, None, at(300), None),
        row("no_next", true, None, None, None),
    ];
    let jobs = next_jobs(&rows);
    let names: Vec<&str> = jobs.iter().map(|job| job.name.as_str()).collect();
    assert_eq!(
        names,
        [
            "backup",
            "topics",
            "report_morning",
            "report_weekly",
            "backup_check"
        ]
    );
    assert!(jobs.windows(2).all(|pair| pair[0].at <= pair[1].at));
}

#[test]
fn hours_are_counted_from_seconds() {
    assert_eq!(hours_since(now(), ago(3)), 3.0);
    assert_eq!(hours_since(now(), now()), 0.0);
    assert!(hours_since(ago(1), now()) < 0.0);
}

#[test]
fn the_constants_the_text_of_the_bot_relies_on_are_pinned() {
    assert_eq!(BACKUP_OLD_AFTER_H, 36);
    assert_eq!(RESTORE_CHECK_OLD_AFTER_D, 40);
    assert_eq!(QUEUE_BACKLOG_AT, 2000);
    assert_eq!(PROCESS_FAILURES_AT, 5);
    assert_eq!(MODEL_FAILURE_MIN_REQUESTS, 5);
    assert_eq!(NEXT_JOBS, 5);
    assert_eq!(FREQUENT_JOBS, ["reconcile", "rollups", "hot"]);
}

proptest! {
    #[test]
    fn a_volume_gets_at_most_one_disk_reason_and_the_right_one(free in 0.0f64..100.0) {
        let mut report = fine();
        report.volumes = vec![volume("archive", free)];
        let found = judge(&report, &storage(), true);
        let disk: Vec<&str> = codes(&found)
            .into_iter()
            .filter(|code| *code == reason::DISK_LOW || *code == reason::DISK_CRITICAL)
            .collect();
        if free < 5.0 {
            prop_assert_eq!(disk, vec![reason::DISK_CRITICAL]);
        } else if free < 10.0 {
            prop_assert_eq!(disk, vec![reason::DISK_LOW]);
        } else {
            prop_assert!(disk.is_empty());
        }
    }

    #[test]
    fn a_ranking_is_sorted_and_never_longer_than_asked(
        counts in proptest::collection::btree_map("[a-z]{1,6}", 0i64..1000, 0..20),
        keep in 0usize..25,
    ) {
        let list = ranked(counts.clone(), keep);
        prop_assert!(list.len() <= keep.min(counts.len()));
        let sorted = list.windows(2).all(|pair| {
            pair[0].count > pair[1].count
                || (pair[0].count == pair[1].count && pair[0].name < pair[1].name)
        });
        prop_assert!(sorted);
    }

    #[test]
    fn the_verdict_is_look_exactly_when_there_is_a_reason(
        free in 0.0f64..100.0,
        failed_jobs in 0i64..3,
        messages in 0i64..3,
        running in any::<bool>(),
    ) {
        let mut report = fine();
        report.volumes = vec![volume("archive", free)];
        report.failures.failed_jobs = failed_jobs;
        report.collected.messages = messages;
        let found = judge(&report, &storage(), running);
        prop_assert_eq!(verdict_of(&found) == Verdict::Look, !found.is_empty());
    }
}

fn spending_with(status: server_common::api::SpendingStatus, state: ChainState) -> SpendingReport {
    SpendingReport {
        at: now(),
        day: "2026-12-21".to_string(),
        zone: "UTC".to_string(),
        warn_percent: 80,
        aliases: vec![server_common::api::AliasSpending {
            alias: "smart".to_string(),
            paid: true,
            limit: Some(1000),
            tokens_in: 500,
            tokens_out: 400,
            calls: 3,
            estimated_calls: 0,
            estimated_tokens: 0,
            percent: Some(90.0),
            status,
            refused: 0,
            models: Vec::new(),
        }],
        chains: vec![server_common::api::ChainFigure {
            alias: "small".to_string(),
            state,
            clean: 1,
            degraded: 0,
            exhausted: 0,
        }],
    }
}

#[test]
fn spending_near_or_at_the_limit_and_a_running_out_chain_are_each_a_reason() {
    let mut report = fine();
    report.spending = Some(spending_with(SpendingStatus::Warning, ChainState::Ok));
    assert_eq!(
        codes(&judge(&report, &storage(), true)),
        [reason::SPENDING_WARN]
    );
    report.spending = Some(spending_with(SpendingStatus::LimitReached, ChainState::Ok));
    assert_eq!(
        codes(&judge(&report, &storage(), true)),
        [reason::SPENDING_LIMIT]
    );
    report.spending = Some(spending_with(SpendingStatus::Ok, ChainState::Exhausted));
    assert_eq!(
        codes(&judge(&report, &storage(), true)),
        [reason::MODELS_EXHAUSTED]
    );
}

#[test]
fn quiet_spending_or_none_known_is_no_reason() {
    let mut report = fine();
    for status in [
        SpendingStatus::Ok,
        SpendingStatus::Free,
        SpendingStatus::Unlimited,
    ] {
        report.spending = Some(spending_with(status, ChainState::Ok));
        assert!(judge(&report, &storage(), true).is_empty());
    }
    report.spending = None;
    assert!(judge(&report, &storage(), true).is_empty());
}

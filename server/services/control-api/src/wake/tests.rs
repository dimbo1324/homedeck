use std::time::Duration;

use jiff::Timestamp;
use pretty_assertions::assert_eq;
use server_common::api::{MissedJob, WakeSummary};
use server_common::ctl::{CollectorChat, CollectorStatus};

use super::{action_ru, catching_up, decide, duration_ru, job_title, message, plural};
use crate::schedules::Misfire;

fn at(text: &str) -> Timestamp {
    text.parse().expect("an instant")
}

fn hourly(count: i64, until: &str) -> Vec<Timestamp> {
    let end = at(until).as_second();
    (0..count)
        .rev()
        .map(|back| Timestamp::from_second(end - back * 3600).expect("an instant"))
        .collect()
}

#[test]
fn skip_runs_nothing() {
    let missed = hourly(5, "2026-05-01T10:00:00Z");
    let decision = decide(Misfire::Skip, &missed, at("2026-05-01T10:30:00Z"), None);
    assert_eq!(decision.action, "skipped");
    assert!(decision.runs.is_empty());
}

#[test]
fn run_once_runs_the_latest_missed_occurrence_only() {
    let missed = hourly(3, "2026-05-01T10:00:00Z");
    let decision = decide(Misfire::RunOnce, &missed, at("2026-05-01T10:30:00Z"), None);
    assert_eq!(decision.action, "ran");
    assert_eq!(decision.runs, vec![at("2026-05-01T10:00:00Z")]);
}

#[test]
fn run_once_within_the_catch_up_window_runs() {
    let missed = vec![at("2026-05-01T10:00:00Z")];
    let now = at("2026-05-04T09:59:59Z");
    let decision = decide(
        Misfire::RunOnce,
        &missed,
        now,
        Some(Duration::from_secs(3 * 86_400)),
    );
    assert_eq!(decision.action, "ran");
}

#[test]
fn run_once_beyond_the_catch_up_window_is_too_old() {
    let missed = vec![at("2026-05-01T10:00:00Z")];
    let now = at("2026-05-04T10:00:01Z");
    let decision = decide(
        Misfire::RunOnce,
        &missed,
        now,
        Some(Duration::from_secs(3 * 86_400)),
    );
    assert_eq!(decision.action, "too_old");
    assert!(decision.runs.is_empty());
}

#[test]
fn run_all_is_capped_at_the_newest_twenty_four() {
    let missed = hourly(40, "2026-05-02T10:00:00Z");
    let decision = decide(Misfire::RunAll, &missed, at("2026-05-02T10:30:00Z"), None);
    assert_eq!(decision.action, "ran");
    assert_eq!(decision.runs.len(), 24);
    assert_eq!(decision.runs.last(), missed.last());
    assert_eq!(decision.runs.first(), missed.get(16));
}

#[test]
fn run_all_with_few_misses_runs_each() {
    let missed = hourly(3, "2026-05-01T10:00:00Z");
    assert_eq!(
        decide(Misfire::RunAll, &missed, at("2026-05-01T10:30:00Z"), None).runs,
        missed
    );
}

#[test]
fn nothing_missed_decides_nothing() {
    let decision = decide(Misfire::RunAll, &[], at("2026-05-01T10:30:00Z"), None);
    assert!(decision.runs.is_empty());
}

#[test]
fn durations_read_in_russian() {
    assert_eq!(duration_ru(10), "менее минуты");
    assert_eq!(duration_ru(5 * 60), "5 мин");
    assert_eq!(duration_ru(9 * 3600 + 12 * 60), "9 ч 12 мин");
    assert_eq!(duration_ru(2 * 86_400 + 3 * 3600), "2 д 3 ч");
    assert_eq!(duration_ru(-4), "менее минуты");
}

#[test]
fn plurals_follow_russian_rules() {
    let word = |n| plural(n, "чат", "чата", "чатов");
    assert_eq!(word(1), "чат");
    assert_eq!(word(2), "чата");
    assert_eq!(word(4), "чата");
    assert_eq!(word(5), "чатов");
    assert_eq!(word(11), "чатов");
    assert_eq!(word(12), "чатов");
    assert_eq!(word(14), "чатов");
    assert_eq!(word(21), "чат");
    assert_eq!(word(22), "чата");
    assert_eq!(word(100), "чатов");
    assert_eq!(word(111), "чатов");
}

fn summary(downtime_s: i64, missed: Vec<MissedJob>) -> WakeSummary {
    WakeSummary {
        at: at("2026-05-01T10:00:00Z"),
        down_since: at("2026-05-01T00:48:00Z"),
        downtime_s,
        chats_catching_up: 14,
        missed_jobs: missed,
    }
}

#[test]
fn the_summary_names_the_downtime_and_the_chats_being_caught_up() {
    let text = message(&summary(9 * 3600 + 12 * 60, Vec::new()), Some(14));
    assert_eq!(text, "Сервер проснулся после 9 ч 12 мин, догоняю 14 чатов");
}

#[test]
fn the_summary_without_chats_to_catch_up_says_they_are_current() {
    let text = message(&summary(600, Vec::new()), Some(0));
    assert_eq!(
        text,
        "Сервер проснулся после 10 мин, все чаты уже актуальны"
    );
}

#[test]
fn the_summary_when_the_collector_stays_silent_says_so() {
    let text = message(&summary(600, Vec::new()), None);
    assert!(text.ends_with("сборщик пока не отвечает"));
}

#[test]
fn the_summary_lists_missed_jobs_with_what_was_done() {
    let missed = vec![
        MissedJob {
            name: "digest.weekly".into(),
            missed_runs: 1,
            misfire: "run_once".into(),
            action: "ran".into(),
        },
        MissedJob {
            name: "topics".into(),
            missed_runs: 2,
            misfire: "run_once".into(),
            action: "too_old".into(),
        },
        MissedJob {
            name: "rollups".into(),
            missed_runs: 9,
            misfire: "skip".into(),
            action: "skipped".into(),
        },
    ];
    let text = message(&summary(86_400, missed), Some(1));
    assert!(text.contains("догоняю 1 чат"));
    assert!(text.contains("Пропущенные задачи: дайджест «weekly» (запущена), кластеры тем (слишком давно, не запускалась), свёртки статистики (пропущена)"));
}

#[test]
fn job_titles_have_russian_names_and_unknown_jobs_keep_theirs() {
    assert_eq!(job_title("backup"), "бэкап Postgres");
    assert_eq!(job_title("digest.monthly"), "дайджест «monthly»");
    assert_eq!(job_title("custom"), "custom");
    assert_eq!(action_ru("ran"), "запущена");
    assert_eq!(action_ru("skipped"), "пропущена");
    assert_eq!(action_ru("too_old"), "слишком давно, не запускалась");
}

fn chat(phase: &str) -> CollectorChat {
    CollectorChat {
        chat_id: 1,
        title: "t".into(),
        phase: phase.into(),
        last_id: 0,
        records: 0,
        newest_date: None,
        oldest_date: None,
        paused: false,
        error: None,
        last_contact_at: None,
        last_recheck_at: None,
        backfill_kind: String::new(),
        backfill_progress: None,
        possible_loss_since: None,
    }
}

#[test]
fn only_chats_in_catch_up_or_head_backfill_count_as_catching_up() {
    let status = CollectorStatus {
        at: at("2026-05-01T10:00:00Z"),
        run_state: "running".into(),
        chats: vec![
            chat("catch_up"),
            chat("head_backfill"),
            chat("live"),
            chat("paused"),
            chat("no_access"),
        ],
        disk: None,
        flood_waits: Vec::new(),
        warnings: Vec::new(),
        library: Vec::new(),
        library_synced: true,
    };
    assert_eq!(catching_up(&status), 2);
}

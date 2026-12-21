use axum::http::StatusCode;
use jiff::Timestamp;
use serde_json::Value;
use server_common::api::ReportKind;
use server_common::config::{ServerConfig, StorageConfig};
use server_db::settings::{self, keys};
use wiremock::matchers::{method, path};
use wiremock::{Mock, ResponseTemplate};

use super::harness::{Harness, Options};
use crate::backup;
use crate::reports;
use crate::reports::disk_watch;

fn frame(payload: &str) -> Vec<u8> {
    let mut out = vec![1, 0, 0, 0];
    out.extend_from_slice(&u32::try_from(payload.len()).expect("small").to_be_bytes());
    out.extend_from_slice(payload.as_bytes());
    out
}

fn finished(process: &str, outcome: &str, extra: &str) -> String {
    format!(
        r#"{{"level":"info","msg":"finished","process":"{process}","outcome":"{outcome}","elapsed_ms":40{extra}}}"#
    )
}

async fn seed_figure(
    harness: &Harness,
    days_ago: i32,
    process: &str,
    label: &str,
    outcome: &str,
    count: i64,
) {
    sqlx::query(
        "INSERT INTO process_figures
            (day, service, process, label, outcome, count, total_ms, max_ms, buckets)
         VALUES ((now() at time zone 'utc')::date - $1, 'agent', $2, $3, $4, $5, $5 * 40, 40,
                 array_fill(0::bigint, ARRAY[16]))",
    )
    .bind(days_ago)
    .bind(process)
    .bind(label)
    .bind(outcome)
    .bind(count)
    .execute(harness.pool())
    .await
    .expect("a figure");
}

async fn columns(harness: &Harness, table: &str) -> Vec<(String, String, String)> {
    sqlx::query_as(
        "SELECT column_name::text, data_type::text, is_nullable::text
         FROM information_schema.columns
         WHERE table_schema = 'public' AND table_name = $1 ORDER BY ordinal_position",
    )
    .bind(table)
    .fetch_all(harness.pool())
    .await
    .expect("columns")
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn migration_0005_creates_the_figures_the_reports_and_the_samples() {
    let harness = Harness::start().await;
    let (applied,): (bool,) =
        sqlx::query_as("SELECT success FROM _sqlx_migrations WHERE version = 5")
            .fetch_one(harness.pool())
            .await
            .expect("migration 5 is recorded");
    assert!(applied);

    let figures: Vec<String> = columns(&harness, "process_figures")
        .await
        .into_iter()
        .map(|(name, _, _)| name)
        .collect();
    assert_eq!(
        figures,
        [
            "day",
            "service",
            "process",
            "label",
            "outcome",
            "count",
            "total_ms",
            "max_ms",
            "buckets",
            "tokens_in",
            "tokens_out",
            "events",
            "bytes",
            "chars",
            "row_count"
        ]
    );
    let report_columns = columns(&harness, "system_reports").await;
    let names: Vec<&str> = report_columns
        .iter()
        .map(|(name, _, _)| name.as_str())
        .collect();
    assert_eq!(names, ["id", "kind", "at", "payload"]);
    assert_eq!(report_columns[3].1, "jsonb");
    let samples = columns(&harness, "storage_samples").await;
    let names: Vec<&str> = samples.iter().map(|(name, _, _)| name.as_str()).collect();
    assert_eq!(names, ["day", "subject", "bytes", "at"]);

    let indexes: Vec<(String,)> = sqlx::query_as(
        "SELECT indexname::text FROM pg_indexes
         WHERE tablename IN ('process_figures', 'system_reports') ORDER BY indexname",
    )
    .fetch_all(harness.pool())
    .await
    .expect("indexes");
    let indexes: Vec<String> = indexes.into_iter().map(|(name,)| name).collect();
    for expected in ["process_figures_process", "system_reports_kind"] {
        assert!(indexes.iter().any(|name| name == expected), "{indexes:?}");
    }

    seed_figure(&harness, 0, "tools.call", "tool=x", "ok", 1).await;
    let duplicate = sqlx::query(
        "INSERT INTO process_figures
            (day, service, process, label, outcome, count, total_ms, max_ms, buckets)
         VALUES ((now() at time zone 'utc')::date, 'agent', 'tools.call', 'tool=x', 'ok', 1, 1, 1,
                 array_fill(0::bigint, ARRAY[16]))",
    )
    .execute(harness.pool())
    .await;
    assert!(
        duplicate.is_err(),
        "one row per day, service, process, label and outcome"
    );
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn the_figures_and_the_log_watermark_move_together_and_a_second_run_changes_nothing() {
    let harness = Harness::start().await;
    let now = Timestamp::now();
    let at = |seconds: i64| Timestamp::from_second(now.as_second() + seconds).expect("an instant");
    let lines = [
        (
            at(-1800),
            finished("tools.call", "ok", r#","tool":"search_messages""#),
        ),
        (
            at(-1700),
            finished("tools.call", "ok", r#","tool":"search_messages""#),
        ),
        (
            at(-1600),
            finished("llm.chat", "ok", r#","prompt_tokens":10"#),
        ),
        (at(-1500), "not a finished line".to_string()),
    ];
    let body: Vec<u8> = lines
        .iter()
        .flat_map(|(at, text)| frame(&format!("{at} {text}\n")))
        .collect();
    Mock::given(method("GET"))
        .and(path("/containers/homedeck-server-agent-1/logs"))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(body))
        .mount(&harness.docker)
        .await;

    backup::logs::archive(&harness.state)
        .await
        .expect("the first archive");
    let watermark: Timestamp = settings::get(harness.pool(), keys::LOG_ARCHIVE_UNTIL)
        .await
        .expect("a setting")
        .expect("the watermark moved");
    let rows: Vec<(String, String, String, i64, i64)> = sqlx::query_as(
        "SELECT service, process, label, count, tokens_in FROM process_figures
         ORDER BY process, label",
    )
    .fetch_all(harness.pool())
    .await
    .expect("figures");
    assert_eq!(
        rows,
        vec![
            ("agent".into(), "llm.chat".into(), String::new(), 1, 10),
            (
                "agent".into(),
                "tools.call".into(),
                "tool=search_messages".into(),
                2,
                0
            ),
        ]
    );

    let second = backup::logs::archive(&harness.state).await;
    assert!(second.is_ok(), "the second archive failed");
    let again: Vec<(String, String, String, i64, i64)> = sqlx::query_as(
        "SELECT service, process, label, count, tokens_in FROM process_figures
         ORDER BY process, label",
    )
    .fetch_all(harness.pool())
    .await
    .expect("figures");
    assert_eq!(again, rows, "a window is counted once");
    let moved: Timestamp = settings::get(harness.pool(), keys::LOG_ARCHIVE_UNTIL)
        .await
        .expect("a setting")
        .expect("a value");
    assert!(moved >= watermark);
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn the_morning_report_counts_what_was_seeded() {
    let harness = Harness::start().await;
    sqlx::query(
        "INSERT INTO failed_jobs (stream, subject, error, attempts) VALUES ('MSG', 'msg.x', 'boom', 5)",
    )
    .execute(harness.pool())
    .await
    .expect("a failed job");
    seed_figure(
        &harness,
        0,
        "tools.call",
        "tool=search_messages",
        "failed",
        4,
    )
    .await;
    seed_figure(&harness, 0, "control.alert", "alert=service_down", "ok", 2).await;
    server_db::partitions::ensure(harness.pool(), Timestamp::now())
        .await
        .expect("a partition");
    sqlx::query(
        "INSERT INTO messages (chat_id, msg_id, date, text)
         SELECT 7, g, now() - interval '1 hour', 'hello' FROM generate_series(1, 3) g",
    )
    .execute(harness.pool())
    .await
    .expect("messages");

    let (status, report) = harness.get("/v1/reports/morning?fresh=true").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(report["failures"]["failed_jobs"], 1);
    assert_eq!(report["failures"]["processes"][0]["name"], "tools.call");
    assert_eq!(report["failures"]["processes"][0]["count"], 4);
    assert_eq!(report["failures"]["alerts"][0]["name"], "service_down");
    assert_eq!(report["collected"]["messages"], 3);
    assert_eq!(report["collected"]["chats"], 1);
    assert!(report["verdict"] == "look" || report["verdict"] == "fine");
    assert_eq!(
        report["verdict"] == "fine",
        report["reasons"].as_array().expect("reasons").is_empty()
    );
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn the_weekly_report_ranks_the_week_and_knows_when_the_history_is_enough() {
    let harness = Harness::start().await;
    seed_figure(&harness, 0, "tools.call", "tool=search_messages", "ok", 5).await;
    seed_figure(&harness, 1, "tools.call", "tool=get_digest", "ok", 2).await;
    let (status, report) = harness.get("/v1/reports/weekly?fresh=true").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(report["history_days"], 2);
    assert_eq!(report["enough_history"], false);
    assert_eq!(report["tools"]["most"][0]["name"], "search_messages");
    assert_eq!(report["tools"]["most"][0]["count"], 5);

    for days_ago in 2..10 {
        seed_figure(&harness, days_ago, "tools.call", "tool=get_digest", "ok", 1).await;
    }
    let (_, report) = harness.get("/v1/reports/weekly?fresh=true").await;
    assert_eq!(report["history_days"], 10);
    assert_eq!(report["enough_history"], true);
}

async fn alerts(harness: &Harness) -> usize {
    harness.count_events("ALERT", "evt.alert.warning").await
        + harness.count_events("ALERT", "evt.alert.critical").await
}

async fn at_of(harness: &Harness, kind: &str, fresh: bool) -> (StatusCode, Value) {
    let suffix = if fresh { "?fresh=true" } else { "" };
    harness.get(&format!("/v1/reports/{kind}{suffix}")).await
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn a_report_is_kept_and_served_until_a_fresh_one_is_asked_for() {
    let harness = Harness::start().await;
    for kind in ["morning", "weekly"] {
        let (status, first) = at_of(&harness, kind, false).await;
        assert_eq!(status, StatusCode::OK, "{kind}");
        let (_, kept) = at_of(&harness, kind, false).await;
        assert_eq!(kept["at"], first["at"], "{kind}: the kept one is served");
        let (rows,): (i64,) = sqlx::query_as("SELECT count(*) FROM system_reports WHERE kind = $1")
            .bind(kind)
            .fetch_one(harness.pool())
            .await
            .expect("a count");
        assert_eq!(rows, 1, "{kind}: reading kept one builds nothing");

        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        let (_, fresh) = at_of(&harness, kind, true).await;
        assert_ne!(fresh["at"], first["at"], "{kind}: fresh builds a new one");
        let (_, after) = at_of(&harness, kind, false).await;
        assert_eq!(after["at"], fresh["at"], "{kind}: the newest is kept");
    }
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn a_scheduled_report_is_kept_and_announced_by_its_code() {
    let harness = Harness::start().await;
    for (kind, code) in [
        (ReportKind::Morning, "report_morning"),
        (ReportKind::Weekly, "report_weekly"),
    ] {
        let summary = reports::run_scheduled(&harness.state, kind)
            .await
            .expect("a scheduled report");
        assert!(summary.contains("report"), "{summary}");
        let alert = eventually_alert(&harness, code).await;
        assert_eq!(alert["payload"]["details"]["kind"], kind.as_str());
    }
}

async fn eventually_alert(harness: &Harness, code: &str) -> Value {
    for subject in ["evt.alert.info", "evt.alert.warning"] {
        if let Some(event) = harness.last_event("ALERT", subject).await
            && event["payload"]["code"] == code
        {
            return event;
        }
    }
    panic!("no alert with the code {code}");
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn the_disk_watch_raises_one_alert_and_not_one_at_every_pass() {
    let config = ServerConfig {
        storage: StorageConfig {
            warn_free_percent: 50.0,
            critical_free_percent: 1.0,
        },
        ..ServerConfig::default()
    };
    let harness = Harness::start_with(Options {
        config,
        ..Options::default()
    })
    .await;
    disk_watch::check(&harness.state).await;
    let first = alerts(&harness).await;
    let (samples,): (i64,) =
        sqlx::query_as("SELECT count(*) FROM storage_samples WHERE subject LIKE 'free:%'")
            .fetch_one(harness.pool())
            .await
            .expect("samples");
    if !cfg!(unix) {
        eprintln!("volumes are told apart on Unix only, where the service runs");
        assert_eq!((samples, first), (0, 0));
        return;
    }
    assert!(
        samples >= 1,
        "a pass samples the free space of every volume"
    );
    if first == 0 {
        eprintln!("this machine has more than half of its disk free: nothing to raise");
        return;
    }
    assert!(
        i64::try_from(first).is_ok_and(|first| first <= samples),
        "one alert per volume at most"
    );
    for _ in 0..3 {
        disk_watch::check(&harness.state).await;
    }
    assert_eq!(alerts(&harness).await, first, "one alert, not one per pass");
    let remembered: Option<Value> = settings::get(harness.pool(), "disk_watch.state")
        .await
        .expect("a setting");
    assert!(remembered.is_some_and(|state| state.as_object().is_some_and(|map| !map.is_empty())));
}

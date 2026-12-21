use std::collections::BTreeSet;

use axum::http::{Method, StatusCode};
use jiff::Timestamp;
use serde_json::{Value, json};
use server_common::api::CLEANUP_PHRASE;
use server_common::ctl::CollectorReply;
use server_db::settings::{self, keys};

use super::harness::{Collector, Harness, Script};
use crate::cleanup::database::{DATA_TABLES, KEPT_TABLES};

fn wiped() -> Script {
    Box::new(|command, _| {
        if command == "wipe_archive" {
            CollectorReply::Wiped {
                chats: 2,
                files: 5,
                bytes: 4096,
                offline_parts: Vec::new(),
            }
        } else {
            CollectorReply::Done
        }
    })
}

async fn scalar(harness: &Harness, sql: &str) -> i64 {
    sqlx::query_scalar(sqlx::AssertSqlSafe(sql.to_string()))
        .fetch_one(harness.pool())
        .await
        .expect("a number")
}

async fn seed(harness: &Harness) {
    let at: Timestamp = "2026-12-01T00:00:00Z".parse().expect("an instant");
    server_db::partitions::ensure(harness.pool(), at)
        .await
        .expect("a partition");
    sqlx::query(
        "INSERT INTO chats (chat_id, title, enabled, local_only, tags, message_count, first_at, last_at)
         VALUES (-1001, 'invented', true, true, ARRAY['banks'], 5, now(), now())",
    )
    .execute(harness.pool())
    .await
    .expect("a chat");
    sqlx::query(
        "INSERT INTO messages (chat_id, msg_id, date, text, archive_part)
         SELECT -1001, g, '2026-12-01T00:00:00Z'::timestamptz + (g || ' seconds')::interval,
                'invented text', '2026-12_001'
         FROM generate_series(1, 5) g",
    )
    .execute(harness.pool())
    .await
    .expect("messages");
    sqlx::query(
        "INSERT INTO archive_progress (chat_id, part, bytes_indexed, records_indexed)
         VALUES (-1001, '2026-12_001.jsonl', 100, 5)",
    )
    .execute(harness.pool())
    .await
    .expect("progress");
    sqlx::query(
        "INSERT INTO archive_state (chat_id, folder, state_hash) VALUES (-1001, 'invented_1001', 'h')",
    )
    .execute(harness.pool())
    .await
    .expect("state");
    sqlx::query("INSERT INTO event_dedup (consumer, event_id) VALUES ('c', 'e')")
        .execute(harness.pool())
        .await
        .expect("a dedup mark");
    settings::set(harness.pool(), "digest.mode", &"auto")
        .await
        .expect("a setting");
}

fn files(harness: &Harness) {
    let paths = &harness.state.env.paths;
    for (folder, name) in [
        (paths.backups.join("postgres/2026-12-01T03-00-00Z"), "a.zip"),
        (paths.backups.join("logs/2026-12-01T03-00-00Z"), "b.zip"),
        (paths.exports.join("digests"), "digest.md"),
    ] {
        std::fs::create_dir_all(&folder).expect("a folder");
        std::fs::write(folder.join(name), vec![0u8; 100]).expect("a file");
    }
}

fn entries(path: &std::path::Path) -> usize {
    std::fs::read_dir(path).map_or(0, Iterator::count)
}

async fn prepare(harness: &Harness, targets: &[&str]) -> (StatusCode, Value) {
    harness
        .post("/v1/cleanup/prepare", Some(json!({ "targets": targets })))
        .await
}

async fn run(harness: &Harness, token: &str, phrase: Option<&str>) -> (StatusCode, Value) {
    harness
        .post(
            "/v1/cleanup/run",
            Some(json!({ "token": token, "phrase": phrase })),
        )
        .await
}

fn token_of(body: &Value) -> String {
    body["token"].as_str().expect("a token").to_string()
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn every_table_of_the_live_schema_is_emptied_or_kept() {
    let harness = Harness::start().await;
    let live: Vec<String> = sqlx::query_scalar(
        "SELECT c.relname::text FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace
         WHERE n.nspname = current_schema() AND c.relkind IN ('r', 'p') AND NOT c.relispartition",
    )
    .fetch_all(harness.pool())
    .await
    .expect("the tables");
    let listed: BTreeSet<&str> = DATA_TABLES.iter().chain(KEPT_TABLES).copied().collect();
    let unlisted: Vec<&String> = live
        .iter()
        .filter(|name| !listed.contains(name.as_str()))
        .collect();
    assert!(
        unlisted.is_empty(),
        "tables nobody decided about: {unlisted:?}"
    );
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn the_overview_measures_every_target() {
    let harness = Harness::start().await;
    seed(&harness).await;
    files(&harness);
    let (status, body) = harness.get("/v1/cleanup").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let targets = body["targets"].as_array().expect("targets");
    assert_eq!(targets.len(), 5);
    let by = |name: &str| {
        targets
            .iter()
            .find(|view| view["target"] == name)
            .expect("a target")
    };
    assert_eq!(by("backups")["items"], 1);
    assert_eq!(by("backups")["bytes"], 100);
    assert_eq!(by("logs")["items"], 1);
    assert_eq!(by("exports")["bytes"], 100);
    assert_eq!(by("database")["items"], 5);
    assert_eq!(body["busy"], false);
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn emptying_the_database_keeps_the_owners_configuration_and_the_partitions() {
    let harness = Harness::start().await;
    seed(&harness).await;
    let schedules = scalar(&harness, "SELECT count(*) FROM schedules").await;
    let partitions = scalar(
        &harness,
        "SELECT count(*) FROM pg_inherits WHERE inhparent = 'messages'::regclass",
    )
    .await;
    harness
        .state
        .bus
        .jetstream()
        .publish("msg.new.test", "{}".into())
        .await
        .expect("published")
        .await
        .expect("acknowledged");
    assert_eq!(harness.count_events("MSG", "msg.new.test").await, 1);

    let (status, plan) = prepare(&harness, &["database"]).await;
    assert_eq!(status, StatusCode::OK, "{plan}");
    assert_eq!(plan["needs_phrase"], false);
    assert!(
        plan["consequences"]
            .as_array()
            .expect("consequences")
            .contains(&json!("database_is_rebuilt_from_archive"))
    );
    let (status, result) = run(&harness, &token_of(&plan), None).await;
    assert_eq!(status, StatusCode::OK, "{result}");
    assert_eq!(result["outcome"], "ok");

    for table in [
        "messages",
        "archive_progress",
        "archive_state",
        "event_dedup",
    ] {
        assert_eq!(
            scalar(&harness, &format!("SELECT count(*) FROM {table}")).await,
            0,
            "{table}"
        );
    }
    let (count, local_only): (i64, bool) =
        sqlx::query_as("SELECT message_count, local_only FROM chats WHERE chat_id = -1001")
            .fetch_one(harness.pool())
            .await
            .expect("the chat stays");
    assert_eq!((count, local_only), (0, true));
    assert_eq!(
        scalar(&harness, "SELECT count(*) FROM schedules").await,
        schedules
    );
    assert_eq!(
        scalar(
            &harness,
            "SELECT count(*) FROM pg_inherits WHERE inhparent = 'messages'::regclass"
        )
        .await,
        partitions
    );
    assert_eq!(harness.count_events("MSG", "msg.new.test").await, 0);
    let mode: Option<String> = settings::get(harness.pool(), "digest.mode")
        .await
        .expect("a setting");
    assert_eq!(mode.as_deref(), Some("auto"));

    let actions: Vec<String> = harness
        .audit_rows()
        .await
        .into_iter()
        .map(|row| row.2)
        .collect();
    let started = actions
        .iter()
        .position(|action| action == "cleanup.started");
    let finished = actions
        .iter()
        .position(|action| action == "cleanup.finished");
    assert!(
        started.is_some() && finished.is_some() && started < finished,
        "{actions:?}"
    );
    let alert = harness
        .last_event("ALERT", "evt.alert.info")
        .await
        .expect("the alert");
    assert!(alert.to_string().contains("cleanup_finished"), "{alert}");
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn backups_logs_and_exports_are_emptied_and_their_folders_stay() {
    let harness = Harness::start().await;
    files(&harness);
    let started = Timestamp::now();
    let (_, plan) = prepare(&harness, &["backups", "logs", "exports"]).await;
    let (status, result) = run(&harness, &token_of(&plan), None).await;
    assert_eq!(status, StatusCode::OK, "{result}");
    assert_eq!(result["outcome"], "ok");
    let paths = &harness.state.env.paths;
    assert_eq!(entries(&paths.backups.join("postgres")), 0);
    assert_eq!(entries(&paths.backups.join("logs")), 0);
    assert_eq!(entries(&paths.exports), 0);
    assert!(paths.backups.join("postgres").is_dir());
    assert!(paths.exports.is_dir());
    let until: Option<Timestamp> = settings::get(harness.pool(), keys::LOG_ARCHIVE_UNTIL)
        .await
        .expect("the watermark");
    assert!(until.expect("moved") >= started);
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn a_token_is_for_its_actor_and_works_once() {
    let harness = Harness::start().await;
    files(&harness);
    let (_, plan) = prepare(&harness, &["exports"]).await;
    let token = token_of(&plan);
    let (status, _) = harness
        .call(
            Method::POST,
            "/v1/cleanup/run",
            "tg:2",
            Some("bot"),
            Some(json!({ "token": token })),
        )
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(run(&harness, &token, None).await.0, StatusCode::OK);
    let (status, body) = run(&harness, &token, None).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    let (status, _) = run(&harness, "no-such-token", None).await;
    assert_eq!(status, StatusCode::CONFLICT);
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn removing_everything_needs_the_typed_phrase_and_a_wrong_one_keeps_the_token() {
    let harness = Harness::start().await;
    let collector = Collector::start(&harness.state.bus, wiped()).await;
    seed(&harness).await;
    files(&harness);
    let all = ["database", "logs", "backups", "archive", "exports"];
    let (_, plan) = prepare(&harness, &all).await;
    assert_eq!(plan["needs_phrase"], true);
    assert_eq!(plan["phrase"], CLEANUP_PHRASE);
    let codes = plan["consequences"].as_array().expect("consequences");
    assert!(codes.contains(&json!("no_way_back")));
    let token = token_of(&plan);

    for typed in [None, Some("yes"), Some("УДАЛИТЬ")] {
        let (status, body) = run(&harness, &token, typed).await;
        assert_eq!(
            (status, body["code"].as_str()),
            (StatusCode::CONFLICT, Some("confirmation_required"))
        );
    }
    assert_eq!(scalar(&harness, "SELECT count(*) FROM messages").await, 5);
    assert_eq!(collector.requests("wipe_archive").len(), 0);

    let (status, result) = run(&harness, &token, Some("удалить всё")).await;
    assert_eq!(status, StatusCode::OK, "{result}");
    assert_eq!(result["outcome"], "ok");
    assert_eq!(result["steps"].as_array().expect("steps").len(), 5);
    assert_eq!(result["steps"][0]["target"], "archive");
    assert_eq!(collector.requests("wipe_archive").len(), 1);
    assert_eq!(scalar(&harness, "SELECT count(*) FROM messages").await, 0);
    assert_eq!(entries(&harness.state.env.paths.exports), 0);
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn the_archive_alone_detaches_the_database_so_new_parts_cannot_erase_old_rows() {
    let harness = Harness::start().await;
    let collector = Collector::start(&harness.state.bus, wiped()).await;
    seed(&harness).await;
    let (_, plan) = prepare(&harness, &["archive"]).await;
    let codes = plan["consequences"].as_array().expect("consequences");
    assert!(codes.contains(&json!("old_messages_only_in_database")));
    let (status, result) = run(&harness, &token_of(&plan), None).await;
    assert_eq!(status, StatusCode::OK, "{result}");
    assert_eq!(result["steps"][0]["items"], 2);
    assert_eq!(collector.requests("wipe_archive").len(), 1);
    assert_eq!(
        collector.requests("wipe_archive")[0].actor,
        "tg:1",
        "the collector is told who asked"
    );
    assert_eq!(
        scalar(&harness, "SELECT count(*) FROM archive_progress").await,
        0
    );
    assert_eq!(
        scalar(&harness, "SELECT count(*) FROM archive_state").await,
        0
    );
    assert_eq!(scalar(&harness, "SELECT count(*) FROM messages").await, 5);
    assert_eq!(
        scalar(
            &harness,
            "SELECT count(*) FROM messages WHERE archive_part IS NOT NULL"
        )
        .await,
        0
    );
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn a_refusing_collector_leaves_the_database_alone_and_the_other_steps_still_run() {
    let harness = Harness::start().await;
    let _collector = Collector::start(
        &harness.state.bus,
        Box::new(|_, _| CollectorReply::Error {
            code: "busy".into(),
            message: "a command still runs".into(),
        }),
    )
    .await;
    seed(&harness).await;
    files(&harness);
    let (_, plan) = prepare(&harness, &["archive", "exports"]).await;
    let (status, result) = run(&harness, &token_of(&plan), None).await;
    assert_eq!(status, StatusCode::OK, "{result}");
    assert_eq!(result["outcome"], "partial");
    assert_eq!(result["steps"][0]["outcome"], "failed");
    assert_eq!(result["steps"][0]["reason"], "collector_busy");
    assert_eq!(result["steps"][1]["outcome"], "ok");
    assert_eq!(
        scalar(&harness, "SELECT count(*) FROM archive_progress").await,
        1
    );
    assert_eq!(entries(&harness.state.env.paths.exports), 0);
    let alert = harness
        .last_event("ALERT", "evt.alert.warning")
        .await
        .expect("a warning");
    assert!(alert.to_string().contains("cleanup_finished"), "{alert}");
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn without_a_collector_the_archive_step_fails_with_its_reason() {
    let harness = Harness::start().await;
    let (_, plan) = prepare(&harness, &["archive"]).await;
    let (status, result) = run(&harness, &token_of(&plan), None).await;
    assert_eq!(status, StatusCode::OK, "{result}");
    assert_eq!(result["outcome"], "failed");
    assert_eq!(result["steps"][0]["reason"], "collector_unavailable");
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn a_running_backup_refuses_the_cleanup_and_keeps_the_token() {
    let harness = Harness::start().await;
    files(&harness);
    let (_, plan) = prepare(&harness, &["backups"]).await;
    let token = token_of(&plan);
    let backup_guard = harness.state.backup_lock.try_lock().expect("a free lock");
    let (status, body) = run(&harness, &token, None).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    let (_, overview) = harness.get("/v1/cleanup").await;
    assert_eq!(overview["busy"], true);
    drop(backup_guard);
    let check_guard = harness.state.check_lock.try_lock().expect("a free lock");
    assert_eq!(run(&harness, &token, None).await.0, StatusCode::CONFLICT);
    drop(check_guard);
    assert_eq!(run(&harness, &token, None).await.0, StatusCode::OK);
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn only_the_owners_doors_may_ask_for_a_cleanup() {
    let harness = Harness::start().await;
    for (actor, channel) in [("mcp", "mcp"), ("tg:1", "api"), ("system", "scheduler")] {
        let (status, _) = harness
            .call(
                Method::POST,
                "/v1/cleanup/prepare",
                actor,
                Some(channel),
                Some(json!({ "targets": ["logs"] })),
            )
            .await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{actor} over {channel}");
    }
    let (status, _) = harness
        .call(
            Method::POST,
            "/v1/cleanup/prepare",
            "cli",
            Some("cli"),
            Some(json!({ "targets": ["logs"] })),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn nothing_chosen_and_unknown_targets_are_bad_requests() {
    let harness = Harness::start().await;
    assert_eq!(prepare(&harness, &[]).await.0, StatusCode::BAD_REQUEST);
    assert_eq!(
        prepare(&harness, &["everything"]).await.0,
        StatusCode::BAD_REQUEST
    );
}

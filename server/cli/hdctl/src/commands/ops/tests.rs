use serde_json::json;
use server_common::api::StatusReport;
use wiremock::matchers::{body_partial_json, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::render_status;
use crate::testkit::{context, output};

fn report() -> serde_json::Value {
    json!({
        "at": "2026-12-20T10:00:00Z", "uptime_s": 7200,
        "services": [
            { "service": "collector", "last_heartbeat": "2026-12-20T09:59:50Z", "state": "up" },
            { "service": "vision", "last_heartbeat": null, "state": "unknown" }
        ],
        "collector": {
            "at": "2026-12-20T10:00:00Z", "run_state": "running",
            "chats": [{
                "chat_id": -1, "title": "t", "phase": "live", "last_id": 50, "records": 49, "newest_date": null, "oldest_date": null,
                "paused": false, "error": null, "last_contact_at": null, "last_recheck_at": null, "backfill_kind": "",
                "backfill_progress": null, "possible_loss_since": null
            }],
            "disk": null, "flood_waits": [], "warnings": ["disk is getting full"], "library": [], "library_synced": true
        },
        "collector_seen_at": "2026-12-20T09:59:55Z",
        "queues": [{ "stream": "MEDIA", "consumer": "transcriber", "pending": 4, "ack_pending": 1, "redelivered": 0 }],
        "disk": { "path": "/data/archive", "total_bytes": 1073741824, "free_bytes": 536870912 },
        "gpu": { "holder": "transcriber", "night_window": "01:00-07:00", "in_night_window": false },
        "last_wake": { "at": "2026-12-20T08:00:00Z", "down_since": "2026-12-19T22:00:00Z", "downtime_s": 28800, "chats_catching_up": 3, "missed_jobs": [] },
        "failed_jobs_24h": 2,
        "version": "0.1.0"
    })
}

#[test]
fn the_status_text_covers_every_section() {
    let text = render_status(serde_json::from_value::<StatusReport>(report()).expect("a report"));
    for needle in [
        "HomeDeck Server 0.1.0 at",
        "control API up 2 h 0 min",
        "collector",
        "unknown",
        "state running",
        "warning: disk is getting full",
        "transcriber",
        "512.0 MiB free of 1.0 GiB",
        "held by transcriber",
        "outside it",
        "down 8 h 0 min",
        "3 chats catching up",
        "Failed jobs in 24 h: 2",
    ] {
        assert!(text.contains(needle), "{needle}\n{text}");
    }
}

#[test]
fn the_status_text_without_a_collector_or_disk_says_so() {
    let mut value = report();
    value["collector"] = json!(null);
    value["disk"] = json!(null);
    value["last_wake"] = json!(null);
    value["gpu"]["holder"] = json!(null);
    let text = render_status(serde_json::from_value(value).expect("a report"));
    assert!(
        text.contains("no status heard yet")
            && text.contains("Disk: unknown")
            && text.contains("GPU: free")
    );
    assert!(!text.contains("Last wake-up"));
}

#[tokio::test]
async fn status_reads_the_status_route() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/v1/status"))
        .respond_with(ResponseTemplate::new(200).set_body_json(report()))
        .expect(1)
        .mount(&server)
        .await;
    let context = context(&server.uri(), &server.uri(), false);
    super::status(&context).await.expect("ok");
    assert!(output(&context).starts_with("HomeDeck Server "));
}

#[tokio::test]
async fn jobs_list_and_run() {
    let server = MockServer::start().await;
    Mock::given(method("GET")).and(path("/v1/jobs")).respond_with(ResponseTemplate::new(200).set_body_json(json!([{
        "name": "topics", "cron": "0 0 2 * * *", "timezone": "America/Montevideo", "enabled": true, "misfire": "run_once",
        "last_run_at": null, "next_run_at": "2026-12-21T05:00:00Z", "last_result": "published job.topics"
    }]))).mount(&server).await;
    Mock::given(method("POST"))
        .and(path("/v1/jobs/topics/run"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(json!({ "accepted": true, "detail": "started", "job_id": "J9" })),
        )
        .expect(1)
        .mount(&server)
        .await;
    let context = context(&server.uri(), &server.uri(), false);
    super::jobs_list(&context).await.expect("ok");
    super::jobs_run(&context, "topics").await.expect("ok");
    let text = output(&context);
    assert!(
        text.contains("topics")
            && text.contains("run_once")
            && text.contains("published job.topics")
    );
    assert!(text.contains("Job started (J9)."));
}

#[tokio::test]
async fn reindex_sends_the_chat_and_the_start() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/reindex"))
        .and(body_partial_json(
            json!({ "chat": "@x", "from": "2026-12-01" }),
        ))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(json!({ "accepted": true, "job_id": "R1" })),
        )
        .expect(1)
        .mount(&server)
        .await;
    let context = context(&server.uri(), &server.uri(), false);
    super::reindex(&context, Some("@x".into()), Some("2026-12-01".into()))
        .await
        .expect("ok");
    assert!(output(&context).contains("Reindex requested (R1)."));
}

fn backup_json() -> serde_json::Value {
    json!({
        "id": "2026-12-20T03-00-00Z",
        "folder": "/data/backups/postgres/2026-12-20T03-00-00Z",
        "volumes": [
            { "number": 1, "file": "homedeck-db-2026-12-20T03-00-00Z-001.zip", "bytes": 1048576, "sha256": "aa" },
            { "number": 2, "file": "homedeck-db-2026-12-20T03-00-00Z-002.zip", "bytes": 1048576, "sha256": "bb" }
        ],
        "pieces": 31, "rows": 12345, "bytes": 2097152, "took_s": 4.25, "kept": 14,
        "logs": { "outcome": "ok", "id": "L", "folder": "/data/backups/logs/L", "volumes": 1, "files": 9,
                  "lines": 777, "bytes": 5000, "kept": 3, "reason": null }
    })
}

#[tokio::test]
async fn backup_now_reports_the_volumes_and_the_log_archive() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/backup"))
        .respond_with(ResponseTemplate::new(200).set_body_json(backup_json()))
        .expect(1)
        .mount(&server)
        .await;
    let context = context(&server.uri(), &server.uri(), false);
    super::backup_now(&context).await.expect("ok");
    let text = output(&context);
    assert!(
        text.contains("2026-12-20T03-00-00Z") && text.contains("2.0 MiB"),
        "{text}"
    );
    assert!(
        text.contains("2 volume(s)") && text.contains("31 pieces") && text.contains("12345 rows"),
        "{text}"
    );
    assert!(text.contains("4.2 s") || text.contains("4.3 s"), "{text}");
    assert!(text.contains("14 kept"));
    assert!(text.contains("Logs: ok, 777 lines in 9 file(s)"), "{text}");
}

#[tokio::test]
async fn a_skipped_log_archive_says_why() {
    let server = MockServer::start().await;
    let mut body = backup_json();
    body["logs"] = json!({ "outcome": "skipped", "id": null, "folder": null, "volumes": 0, "files": 0,
        "lines": 0, "bytes": 0, "kept": 0, "reason": "no Docker proxy is configured" });
    Mock::given(method("POST"))
        .and(path("/v1/backup"))
        .respond_with(ResponseTemplate::new(200).set_body_json(body))
        .mount(&server)
        .await;
    let context = context(&server.uri(), &server.uri(), false);
    super::backup_now(&context).await.expect("ok");
    let text = output(&context);
    assert!(
        text.contains("Logs: skipped (no Docker proxy is configured)"),
        "{text}"
    );
}

#[tokio::test]
async fn backup_list_shows_both_kinds_newest_first() {
    let server = MockServer::start().await;
    let one = |id: &str| {
        json!({ "id": id, "started_at": "2026-12-20T03:00:00Z", "finished_at": "2026-12-20T03:01:00Z",
        "volumes": 2, "bytes": 2097152, "server_version": "0.1.0" })
    };
    Mock::given(method("GET"))
        .and(path("/v1/backups"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "postgres": [one("2026-12-20T03-00-00Z"), one("2026-12-19T03-00-00Z")],
            "logs": [one("2026-12-20T03-01-00Z")]
        })))
        .expect(1)
        .mount(&server)
        .await;
    let context = context(&server.uri(), &server.uri(), false);
    super::backup_list(&context).await.expect("ok");
    let text = output(&context);
    assert!(
        text.contains("Database backups") && text.contains("Log archives"),
        "{text}"
    );
    let newer = text.find("2026-12-20T03-00-00Z").expect("newer");
    let older = text.find("2026-12-19T03-00-00Z").expect("older");
    assert!(newer < older);
}

fn check_json(ok: bool, failures: &[&str]) -> serde_json::Value {
    json!({ "id": "2026-12-20T03-00-00Z", "ok": ok, "volumes": 2, "pieces": 31, "tables": 20, "rows": 99,
        "took_s": 1.5, "failures": failures })
}

#[tokio::test]
async fn a_passing_check_succeeds_and_names_the_backup() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/backup/check"))
        .and(wiremock::matchers::body_json(
            json!({ "id": "2026-12-20T03-00-00Z" }),
        ))
        .respond_with(ResponseTemplate::new(200).set_body_json(check_json(true, &[])))
        .expect(1)
        .mount(&server)
        .await;
    let context = context(&server.uri(), &server.uri(), false);
    super::backup_check(&context, Some("2026-12-20T03-00-00Z".into()))
        .await
        .expect("ok");
    let text = output(&context);
    assert!(
        text.contains("restores") && text.contains("20 tables"),
        "{text}"
    );
}

#[tokio::test]
async fn a_failing_check_prints_each_failure_and_exits_with_an_error() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/backup/check"))
        .and(wiremock::matchers::body_json(json!({ "id": null })))
        .respond_with(ResponseTemplate::new(200).set_body_json(check_json(
            false,
            &[
                "volume 2 (x.zip) is missing",
                "table public.chats: restored 3 rows, the manifest says 4",
            ],
        )))
        .mount(&server)
        .await;
    let context = context(&server.uri(), &server.uri(), false);
    let error = super::backup_check(&context, None)
        .await
        .expect_err("failed");
    assert!(error.to_string().contains("did not pass"));
    let text = output(&context);
    assert!(
        text.contains("FAILS") && text.contains("volume 2 (x.zip) is missing"),
        "{text}"
    );
    assert!(
        text.contains("restored 3 rows, the manifest says 4"),
        "{text}"
    );
}

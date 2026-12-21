use std::io::Cursor;

use pretty_assertions::assert_eq;
use serde_json::{Value, json};
use wiremock::matchers::{body_json, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::*;
use crate::testkit::{context, output};

fn args(flags: &[&str]) -> CleanupArgs {
    CleanupArgs {
        database: flags.contains(&"database"),
        logs: flags.contains(&"logs"),
        backups: flags.contains(&"backups"),
        archive: flags.contains(&"archive"),
        exports: flags.contains(&"exports"),
        all: flags.contains(&"all"),
        yes: flags.contains(&"yes"),
    }
}

fn view(target: &str, bytes: u64, items: u64) -> Value {
    json!({ "target": target, "bytes": bytes, "items": items, "effect": "x", "error": null })
}

fn plan(needs_phrase: bool) -> Value {
    json!({
        "token": "tok-1",
        "expires_at": "2026-12-21T12:10:00Z",
        "remove": [view("logs", 2048, 3)],
        "keep": [view("database", 9_000_000, 1200)],
        "consequences": ["old_logs_lost", "container_logs_stay"],
        "needs_phrase": needs_phrase,
        "phrase": if needs_phrase { json!("УДАЛИТЬ ВСЁ") } else { Value::Null },
    })
}

fn result_json() -> Value {
    json!({
        "outcome": "partial",
        "steps": [
            { "target": "logs", "outcome": "ok", "items": 3, "bytes": 2048, "reason": null },
            { "target": "archive", "outcome": "failed", "items": 0, "bytes": 0,
              "reason": "collector_unavailable" }
        ],
        "took_s": 0.4
    })
}

#[test]
fn the_flags_choose_the_targets_in_a_fixed_order() {
    assert_eq!(
        chosen(&args(&["logs", "database"])).unwrap(),
        vec![CleanupTarget::Database, CleanupTarget::Logs]
    );
    assert_eq!(
        chosen(&args(&["all"])).unwrap(),
        CleanupTarget::ALL.to_vec()
    );
}

#[test]
fn choosing_nothing_is_a_usage_error() {
    let error = chosen(&args(&[])).expect_err("refused");
    assert!(matches!(error, CliError::Usage(_)));
    assert_eq!(error.exit_code(), 2);
}

#[test]
fn every_consequence_code_has_a_sentence() {
    for code in [
        consequence::DATABASE_IS_REBUILT_FROM_ARCHIVE,
        consequence::SEARCH_EMPTY_UNTIL_REINDEXED,
        consequence::ENRICHMENT_IS_REDONE,
        consequence::DIGESTS_AND_CONVERSATIONS_LOST,
        consequence::SEARCH_LOSES_OLD_MESSAGES,
        consequence::OLD_MESSAGES_ONLY_IN_DATABASE,
        consequence::COLLECTION_RESTARTS_FROM_TELEGRAM,
        consequence::COLLECTOR_RESTARTS,
        consequence::NO_BACKUP_LEFT,
        consequence::NO_WAY_BACK,
        consequence::OLD_LOGS_LOST,
        consequence::CONTAINER_LOGS_STAY,
        consequence::EXPORTS_LOST,
    ] {
        assert_ne!(consequence_text(code), code, "{code}");
    }
    assert_eq!(consequence_text("something_new"), "something_new");
}

#[tokio::test]
async fn a_partial_cleanup_is_prepared_confirmed_and_run() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/cleanup/prepare"))
        .and(body_json(json!({ "targets": ["logs"] })))
        .respond_with(ResponseTemplate::new(200).set_body_json(plan(false)))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/v1/cleanup/run"))
        .and(body_json(json!({ "token": "tok-1", "phrase": null })))
        .respond_with(ResponseTemplate::new(200).set_body_json(result_json()))
        .expect(1)
        .mount(&server)
        .await;
    let context = context(&server.uri(), &server.uri(), false);
    let mut input = Cursor::new(b"y\n".to_vec());
    run_with(&context, args(&["logs"]), true, &mut input)
        .await
        .expect("ok");
    let text = output(&context);
    assert!(text.contains("This will be removed"), "{text}");
    assert!(text.contains("This stays"), "{text}");
    assert!(
        text.contains("Docker's own rotated log files stay"),
        "{text}"
    );
    assert!(text.contains("partial"), "{text}");
    assert!(text.contains("collector_unavailable"), "{text}");
}

#[tokio::test]
async fn saying_no_runs_nothing() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/cleanup/prepare"))
        .respond_with(ResponseTemplate::new(200).set_body_json(plan(false)))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/v1/cleanup/run"))
        .respond_with(ResponseTemplate::new(200).set_body_json(result_json()))
        .expect(0)
        .mount(&server)
        .await;
    let context = context(&server.uri(), &server.uri(), false);
    let mut input = Cursor::new(b"n\n".to_vec());
    let error = run_with(&context, args(&["logs"]), true, &mut input)
        .await
        .expect_err("cancelled");
    assert_eq!(error.to_string(), "cancelled");
}

#[tokio::test]
async fn removing_everything_sends_the_typed_phrase_even_with_yes() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/cleanup/prepare"))
        .and(body_json(json!({
            "targets": ["database", "logs", "backups", "archive", "exports"]
        })))
        .respond_with(ResponseTemplate::new(200).set_body_json(plan(true)))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/v1/cleanup/run"))
        .and(body_json(
            json!({ "token": "tok-1", "phrase": "УДАЛИТЬ ВСЁ" }),
        ))
        .respond_with(ResponseTemplate::new(200).set_body_json(result_json()))
        .expect(1)
        .mount(&server)
        .await;
    let context = context(&server.uri(), &server.uri(), false);
    let mut input = Cursor::new("УДАЛИТЬ ВСЁ\n".as_bytes().to_vec());
    run_with(&context, args(&["all", "yes"]), true, &mut input)
        .await
        .expect("ok");
}

#[tokio::test]
async fn removing_everything_without_a_terminal_is_refused_before_anything_runs() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/cleanup/prepare"))
        .respond_with(ResponseTemplate::new(200).set_body_json(plan(true)))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/v1/cleanup/run"))
        .respond_with(ResponseTemplate::new(200).set_body_json(result_json()))
        .expect(0)
        .mount(&server)
        .await;
    let context = context(&server.uri(), &server.uri(), false);
    let mut input = Cursor::new("УДАЛИТЬ ВСЁ\n".as_bytes().to_vec());
    let error = run_with(&context, args(&["all", "yes"]), false, &mut input)
        .await
        .expect_err("refused");
    assert!(matches!(error, CliError::Usage(_)));
}

#[tokio::test]
async fn a_refusal_of_the_server_is_reported_as_it_came() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/cleanup/prepare"))
        .respond_with(ResponseTemplate::new(200).set_body_json(plan(false)))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/v1/cleanup/run"))
        .respond_with(ResponseTemplate::new(409).set_body_json(
            json!({ "code": "conflict", "message": "a cleanup, a backup or a restore check is running" }),
        ))
        .mount(&server)
        .await;
    let context = context(&server.uri(), &server.uri(), false);
    let mut input = Cursor::new(b"y\n".to_vec());
    let error = run_with(&context, args(&["logs"]), true, &mut input)
        .await
        .expect_err("refused");
    assert!(matches!(error, CliError::Api { ref code, .. } if code == "conflict"));
}

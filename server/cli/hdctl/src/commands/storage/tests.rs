use std::io::Cursor;

use pretty_assertions::assert_eq;
use serde_json::{Value, json};
use wiremock::matchers::{body_json, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::*;
use crate::testkit::{context, output};

fn overview() -> Value {
    json!({
        "installation": "inst",
        "parts": [
            { "number": 1, "host_path": "C:/data", "attached": true, "online": true,
              "active_for": ["backups"], "opened_at": null, "chats": 2, "messages": 10,
              "bytes": 2048, "first_at": null, "last_at": null, "last_seen_at": null,
              "offline_since": null },
            { "number": 2, "host_path": "E:/two", "attached": true, "online": false,
              "active_for": ["archive"], "opened_at": null, "chats": 0, "messages": 0,
              "bytes": 0, "first_at": null, "last_at": null, "last_seen_at": null,
              "offline_since": "2026-12-22T01:00:00Z" }
        ],
        "busy": false
    })
}

fn plan() -> Value {
    json!({
        "token": "tok-9", "expires_at": "2026-12-21T12:10:00Z", "number": 2,
        "kinds": ["archive", "backups"],
        "consequences": ["collection_pauses_for_a_minute", "nothing_already_written_is_moved"]
    })
}

#[tokio::test]
async fn the_list_shows_every_part_and_whether_its_disk_is_there() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/v1/storage"))
        .respond_with(ResponseTemplate::new(200).set_body_json(overview()))
        .mount(&server)
        .await;
    let context = context(&server.uri(), &server.uri(), false);
    run(&context, StorageCommand::List).await.unwrap();
    let shown = output(&context);
    assert!(shown.contains("C:/data") && shown.contains("E:/two"));
    assert!(shown.contains("no (not found)"));
    assert!(shown.contains("archive"));
}

fn switch_args(yes: bool) -> StorageSwitchArgs {
    StorageSwitchArgs {
        number: 2,
        only: Vec::new(),
        yes,
    }
}

#[tokio::test]
async fn a_switch_prepares_asks_and_runs_with_the_token() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/storage/switch/prepare"))
        .and(body_json(json!({ "number": 2, "only": [] })))
        .respond_with(ResponseTemplate::new(200).set_body_json(plan()))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/v1/storage/switch/run"))
        .and(body_json(json!({ "token": "tok-9" })))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "outcome": "ok", "number": 2, "took_s": 1.5,
            "steps": [{ "kind": "archive", "outcome": "ok", "reason": null,
                        "chats": 2, "files": 4, "bytes": 1024 }]
        })))
        .expect(1)
        .mount(&server)
        .await;
    let context = context(&server.uri(), &server.uri(), false);
    switch_with(&context, switch_args(false), true, &mut Cursor::new("y\n"))
        .await
        .unwrap();
    let shown = output(&context);
    assert!(shown.contains("collection stops for about a minute"));
    assert!(shown.contains("Switch to part 2: ok"));
}

#[tokio::test]
async fn without_a_yes_or_a_terminal_nothing_is_switched() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/storage/switch/prepare"))
        .respond_with(ResponseTemplate::new(200).set_body_json(plan()))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/v1/storage/switch/run"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({})))
        .expect(0)
        .mount(&server)
        .await;
    let context = context(&server.uri(), &server.uri(), false);
    let refused = switch_with(&context, switch_args(false), false, &mut Cursor::new("")).await;
    assert!(refused.is_err());
    let declined = switch_with(&context, switch_args(false), true, &mut Cursor::new("n\n")).await;
    assert!(declined.is_err());
}

#[tokio::test]
async fn an_api_refusal_is_shown_and_nothing_is_asked() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/storage/switch/prepare"))
        .respond_with(ResponseTemplate::new(409).set_body_json(json!({
            "code": "conflict", "message": "part 2 is not attached, or its folder is not there"
        })))
        .mount(&server)
        .await;
    let context = context(&server.uri(), &server.uri(), false);
    let error = switch_with(&context, switch_args(true), true, &mut Cursor::new(""))
        .await
        .unwrap_err();
    assert!(error.to_string().contains("not attached"));
}

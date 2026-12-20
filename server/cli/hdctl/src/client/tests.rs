use std::time::Duration;

use reqwest::Method;
use serde_json::json;
use wiremock::matchers::{body_json, header, method, path, query_param};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::{Client, SHORT, Target, decode};
use crate::error::CliError;
use crate::testkit::{TOKEN, client};

#[tokio::test]
async fn every_request_carries_the_token_the_actor_and_the_channel() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/v1/status"))
        .and(header("authorization", format!("Bearer {TOKEN}").as_str()))
        .and(header("x-actor", "cli"))
        .and(header("x-channel", "cli"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "ok": true })))
        .expect(1)
        .mount(&server)
        .await;
    let answer = client(&server.uri(), &server.uri())
        .get(&["v1", "status"], &[])
        .await
        .expect("an answer");
    assert_eq!(answer, json!({ "ok": true }));
}

#[tokio::test]
async fn the_agent_target_goes_to_the_agent_address() {
    let api = MockServer::start().await;
    let agent = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/ask"))
        .and(body_json(json!({ "question": "q" })))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({})))
        .expect(1)
        .mount(&agent)
        .await;
    let result = client(&api.uri(), &agent.uri())
        .call(
            Target::Agent,
            Method::POST,
            &["v1", "ask"],
            &[],
            Some(json!({ "question": "q" })),
            SHORT,
        )
        .await;
    assert!(result.is_ok());
    assert!(api.received_requests().await.expect("recorded").is_empty());
}

#[tokio::test]
async fn query_pairs_are_sent() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/v1/digests"))
        .and(query_param("status", "draft"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([])))
        .expect(1)
        .mount(&server)
        .await;
    client(&server.uri(), &server.uri())
        .get(&["v1", "digests"], &[("status", "draft".to_string())])
        .await
        .expect("an answer");
}

#[tokio::test]
async fn a_slash_in_a_key_cannot_add_a_path_segment() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({})))
        .mount(&server)
        .await;
    client(&server.uri(), &server.uri())
        .post(&["v1", "chats", "https://t.me/some_chat", "pause"], None)
        .await
        .expect("an answer");
    let requests = server.received_requests().await.expect("recorded");
    let path = requests[0].url.path();
    assert!(
        path.starts_with("/v1/chats/https:%2F%2Ft.me%2Fsome_chat/pause")
            || path.contains("%2F%2Ft.me%2Fsome_chat"),
        "{path}"
    );
    assert!(path.ends_with("/pause"));
}

#[tokio::test]
async fn a_trailing_slash_in_the_base_address_is_harmless() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/v1/jobs"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([])))
        .expect(1)
        .mount(&server)
        .await;
    let base = format!("{}/", server.uri());
    client(&base, &base)
        .get(&["v1", "jobs"], &[])
        .await
        .expect("an answer");
}

#[tokio::test]
async fn unauthorized_and_forbidden_are_exit_code_three() {
    for status in [401, 403] {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .respond_with(
                ResponseTemplate::new(status)
                    .set_body_json(json!({ "code": "unauthorized", "message": "no" })),
            )
            .mount(&server)
            .await;
        let error = client(&server.uri(), &server.uri())
            .get(&["v1", "status"], &[])
            .await
            .expect_err("an error");
        assert_eq!(error.exit_code(), 3, "{status}");
        assert!(matches!(error, CliError::Unauthorized(message) if message == "no"));
    }
}

#[tokio::test]
async fn an_api_error_body_becomes_its_code_and_message() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(
            ResponseTemplate::new(409).set_body_json(
                json!({ "code": "confirmation_required", "message": "needs confirm" }),
            ),
        )
        .mount(&server)
        .await;
    let error = client(&server.uri(), &server.uri())
        .post(&["v1", "x"], None)
        .await
        .expect_err("an error");
    assert!(
        matches!(&error, CliError::Api { code, message } if code == "confirmation_required" && message == "needs confirm")
    );
    assert_eq!(error.exit_code(), 1);
}

#[tokio::test]
async fn a_failure_without_an_api_error_body_is_generic_and_never_echoes_the_body() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(500).set_body_string("<html>secret stack trace</html>"))
        .mount(&server)
        .await;
    let error = client(&server.uri(), &server.uri())
        .get(&["v1", "x"], &[])
        .await
        .expect_err("an error");
    match error {
        CliError::Api { code, message } => {
            assert_eq!(code, "http_500");
            assert!(!message.contains("secret"));
        }
        other => panic!("{other:?}"),
    }
}

#[tokio::test]
async fn an_empty_success_is_null_and_a_non_json_success_is_an_error() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/empty"))
        .respond_with(ResponseTemplate::new(204))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/text"))
        .respond_with(ResponseTemplate::new(200).set_body_string("hello"))
        .mount(&server)
        .await;
    let api = client(&server.uri(), &server.uri());
    assert_eq!(
        api.get(&["empty"], &[]).await.expect("null"),
        serde_json::Value::Null
    );
    assert!(matches!(
        api.get(&["text"], &[]).await,
        Err(CliError::Other(_))
    ));
}

#[tokio::test]
async fn a_refused_connection_is_a_transport_error_naming_the_target_only() {
    let api = client("http://127.0.0.1:1", "http://127.0.0.1:1");
    match api.get(&["v1", "status"], &[]).await.expect_err("an error") {
        CliError::Transport { target, reason } => {
            assert_eq!(target, "the control API");
            assert!(!reason.contains("127.0.0.1"));
        }
        other => panic!("{other:?}"),
    }
    let agent = api
        .call(Target::Agent, Method::GET, &["x"], &[], None, SHORT)
        .await
        .expect_err("an error");
    assert!(matches!(agent, CliError::Transport { target, .. } if target == "the agent"));
}

#[tokio::test]
async fn a_slow_server_times_out() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(200).set_delay(Duration::from_secs(3)))
        .mount(&server)
        .await;
    let error = client(&server.uri(), &server.uri())
        .call(
            Target::Api,
            Method::GET,
            &["slow"],
            &[],
            None,
            Duration::from_millis(200),
        )
        .await
        .expect_err("an error");
    assert!(matches!(error, CliError::Transport { reason, .. } if reason.contains("timed out")));
}

#[tokio::test]
async fn an_address_that_is_not_a_url_is_a_usage_error() {
    let bad = Client::new("not a url".into(), "http://x".into(), "t".into()).expect("a client");
    let error = bad.get(&["v1"], &[]).await.expect_err("an error");
    assert_eq!(error.exit_code(), 2);
}

#[test]
fn decoding_a_wrong_shape_is_a_generic_error() {
    let error = decode::<Vec<u32>>(json!({ "a": 1 })).expect_err("an error");
    assert!(matches!(error, CliError::Other(message) if !message.contains('1')));
}

use serde_json::json;
use wiremock::matchers::{body_partial_json, method, path, path_regex, query_param};
use wiremock::{Mock, MockServer, ResponseTemplate};

use crate::args::ChatsCommand;
use crate::error::CliError;
use crate::testkit::{chat_json, context, output};

async fn run(server: &MockServer, command: ChatsCommand) -> (Result<(), CliError>, String) {
    let context = context(&server.uri(), &server.uri(), false);
    let result = super::run(&context, command).await;
    (result, output(&context))
}

#[tokio::test]
async fn the_list_shows_one_row_per_chat_with_its_state() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/v1/chats"))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(json!([chat_json("@uy_bancos", Some(-1001))])),
        )
        .mount(&server)
        .await;
    let (result, text) = run(&server, ChatsCommand::List).await;
    result.expect("ok");
    assert!(
        text.contains("Bancos")
            && text.contains("-1001")
            && text.contains("live")
            && text.contains("banks"),
        "{text}"
    );
    assert!(text.lines().next().expect("a header").starts_with("chat"));
}

#[tokio::test]
async fn an_empty_library_says_so() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([])))
        .mount(&server)
        .await;
    let (result, text) = run(&server, ChatsCommand::List).await;
    result.expect("ok");
    assert!(text.contains("No chats"));
}

#[tokio::test]
async fn add_sends_the_reference_and_the_options() {
    let server = MockServer::start().await;
    Mock::given(method("POST")).and(path("/v1/chats"))
        .and(body_partial_json(json!({ "reference": "@uy_bancos", "name": "Bancos", "tags": ["banks", "uy"], "local_only": true })))
        .respond_with(ResponseTemplate::new(201).set_body_json(chat_json("@uy_bancos", None)))
        .expect(1)
        .mount(&server).await;
    let command = ChatsCommand::Add {
        reference: "@uy_bancos".into(),
        name: Some("Bancos".into()),
        tags: vec!["banks".into(), "uy".into()],
        local_only: Some(true),
    };
    let (result, text) = run(&server, command).await;
    result.expect("ok");
    assert!(text.starts_with("added @uy_bancos"));
}

#[tokio::test]
async fn remove_with_yes_sends_the_confirmation() {
    let server = MockServer::start().await;
    Mock::given(method("DELETE"))
        .and(path_regex(r"^/v1/chats/(%40|@)uy_bancos$"))
        .and(query_param("confirm", "true"))
        .respond_with(ResponseTemplate::new(200).set_body_json(
            json!({ "accepted": true, "detail": "removed from the library", "job_id": null }),
        ))
        .expect(1)
        .mount(&server)
        .await;
    let (result, text) = run(
        &server,
        ChatsCommand::Remove {
            reference: "@uy_bancos".into(),
            yes: true,
        },
    )
    .await;
    result.expect("ok");
    assert!(text.contains("removed from the library"));
}

#[tokio::test]
async fn pause_and_resume_address_a_chat_or_the_whole_collector() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/collector/pause"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "accepted": true })))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/v1/chats/uy_bancos/resume"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "accepted": true })))
        .expect(1)
        .mount(&server)
        .await;
    let (first, text) = run(&server, ChatsCommand::Pause { reference: None }).await;
    first.expect("ok");
    assert!(text.contains("pause: the collector"));
    let (second, text) = run(
        &server,
        ChatsCommand::Resume {
            reference: Some("uy_bancos".into()),
        },
    )
    .await;
    second.expect("ok");
    assert!(text.contains("resume: uy_bancos"));
}

#[tokio::test]
async fn set_builds_a_patch_from_key_value_pairs() {
    let server = MockServer::start().await;
    Mock::given(method("PATCH")).and(path("/v1/chats/uy_bancos"))
        .and(body_partial_json(json!({ "local_only": true, "enabled": false, "tags": ["a", "b"], "lang_hint": "es", "name": "Nuevo" })))
        .respond_with(ResponseTemplate::new(200).set_body_json(chat_json("@uy_bancos", None)))
        .expect(1)
        .mount(&server).await;
    let assignments = [
        "local_only=true",
        "enabled=false",
        "tags= a, b ,",
        "lang_hint=es",
        "name=Nuevo",
    ]
    .map(String::from)
    .to_vec();
    let (result, text) = run(
        &server,
        ChatsCommand::Set {
            reference: "uy_bancos".into(),
            assignments,
        },
    )
    .await;
    result.expect("ok");
    assert!(text.starts_with("updated"));
}

#[tokio::test]
async fn set_with_a_bad_pair_is_a_usage_error_and_sends_nothing() {
    let server = MockServer::start().await;
    for bad in ["nokey", "local_only=maybe", "colour=blue", "enabled=1"] {
        let (result, _) = run(
            &server,
            ChatsCommand::Set {
                reference: "x".into(),
                assignments: vec![bad.into()],
            },
        )
        .await;
        let error = result.expect_err("an error");
        assert_eq!(error.exit_code(), 2, "{bad}");
    }
    assert!(
        server
            .received_requests()
            .await
            .expect("recorded")
            .is_empty()
    );
}

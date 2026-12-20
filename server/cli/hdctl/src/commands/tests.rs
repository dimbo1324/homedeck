use std::io::Cursor;

use serde_json::json;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::confirm_with;
use crate::error::CliError;
use crate::testkit::{context, output};

#[test]
fn yes_skips_the_question_entirely() {
    let mut input = Cursor::new(Vec::new());
    assert!(confirm_with("sure?", true, false, &mut input).is_ok());
}

#[test]
fn without_a_terminal_and_without_yes_the_answer_is_a_usage_error() {
    let mut input = Cursor::new(b"y\n".to_vec());
    let error = confirm_with("sure?", false, false, &mut input).expect_err("refused");
    assert!(matches!(error, CliError::Usage(_)));
    assert_eq!(error.exit_code(), 2);
    assert_eq!(input.position(), 0, "nothing was read");
}

#[test]
fn on_a_terminal_only_y_or_yes_confirms() {
    for (answer, accepted) in [
        ("y\n", true),
        ("Y\n", true),
        ("yes\n", true),
        (" YES \n", true),
        ("n\n", false),
        ("\n", false),
        ("yep\n", false),
        ("", false),
    ] {
        let mut input = Cursor::new(answer.as_bytes().to_vec());
        assert_eq!(
            confirm_with("sure?", false, true, &mut input).is_ok(),
            accepted,
            "{answer:?}"
        );
    }
}

#[tokio::test]
async fn json_mode_prints_the_answer_as_it_came() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/v1/jobs"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([{ "anything": 1 }])))
        .mount(&server)
        .await;
    let context = context(&server.uri(), &server.uri(), true);
    super::dispatch(
        &context,
        crate::args::Command::Jobs(crate::args::JobsCommand::List),
    )
    .await
    .expect("ok");
    let text = output(&context);
    assert!(text.contains("\"anything\": 1"), "{text}");
}

#[tokio::test]
async fn an_error_from_the_server_is_returned_not_printed() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(
            ResponseTemplate::new(503)
                .set_body_json(json!({ "code": "collector_unavailable", "message": "silent" })),
        )
        .mount(&server)
        .await;
    let context = context(&server.uri(), &server.uri(), false);
    let error = super::dispatch(&context, crate::args::Command::Status)
        .await
        .expect_err("an error");
    assert!(matches!(error, CliError::Api { code, .. } if code == "collector_unavailable"));
    assert!(output(&context).is_empty());
}

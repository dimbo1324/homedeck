use serde_json::json;
use wiremock::matchers::{body_json, header, method, path, query_param};
use wiremock::{Mock, MockServer, ResponseTemplate};

use crate::args::TelegramCommand;
use crate::testkit::{context, output};

#[tokio::test]
async fn dialogs_are_listed_in_a_table() {
    let server = MockServer::start().await;
    Mock::given(method("GET")).and(path("/v1/telegram/dialogs"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([
            { "chat_id": -100, "title": "Bancos", "username": "uy_bancos", "kind": "supergroup", "members": 1200 },
            { "chat_id": 5, "title": "Friend", "username": null, "kind": "user", "members": null }
        ])))
        .mount(&server).await;
    let context = context(&server.uri(), &server.uri(), false);
    super::run(&context, TelegramCommand::Dialogs)
        .await
        .expect("ok");
    let text = output(&context);
    assert!(
        text.contains("uy_bancos") && text.contains("1200") && text.contains("supergroup"),
        "{text}"
    );
}

#[tokio::test]
async fn logout_with_yes_confirms_in_the_query() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/telegram/logout"))
        .and(query_param("confirm", "true"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "accepted": true })))
        .expect(1)
        .mount(&server)
        .await;
    let context = context(&server.uri(), &server.uri(), false);
    super::run(&context, TelegramCommand::Logout { yes: true })
        .await
        .expect("ok");
    assert!(output(&context).contains("signed out"));
}

#[tokio::test]
async fn a_login_step_goes_to_its_route_on_the_cli_channel() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/telegram/login/password"))
        .and(header("x-channel", "cli"))
        .and(body_json(json!({ "password": "pw" })))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(json!({ "step": "signed_in", "problem": null })),
        )
        .expect(1)
        .mount(&server)
        .await;
    let context = context(&server.uri(), &server.uri(), false);
    let state = super::step(&context, "password", json!({ "password": "pw" }))
        .await
        .expect("a state");
    assert_eq!(state.step, "signed_in");
}

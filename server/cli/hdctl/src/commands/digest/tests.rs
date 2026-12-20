use serde_json::json;
use wiremock::matchers::{body_partial_json, method, path, query_param};
use wiremock::{Mock, MockServer, ResponseTemplate};

use crate::args::DigestCommand;
use crate::testkit::{context, output};

fn digest(status: &str) -> serde_json::Value {
    json!({
        "id": 7, "status": status, "target": "@my_channel", "period_from": "2026-12-07T10:00:00Z",
        "period_to": "2026-12-14T10:00:00Z", "content_md": "# Дайджест\n\ntext", "items": [], "model": null,
        "created_at": "2026-12-14T10:00:00Z", "decided_at": null, "publish_at": null, "published_ids": [], "telegraph_url": null
    })
}

#[tokio::test]
async fn create_sends_the_period_and_the_target() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/digests"))
        .and(body_partial_json(
            json!({ "period": "week", "target": "@c" }),
        ))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(
                json!({ "accepted": true, "detail": "last 7 days", "job_id": "J1" }),
            ),
        )
        .expect(1)
        .mount(&server)
        .await;
    let context = context(&server.uri(), &server.uri(), false);
    super::run(
        &context,
        DigestCommand::Create {
            period: Some("week".into()),
            target: Some("@c".into()),
        },
    )
    .await
    .expect("ok");
    let text = output(&context);
    assert!(
        text.contains("for last 7 days") && text.contains("job J1"),
        "{text}"
    );
}

#[tokio::test]
async fn list_filters_by_status_and_shows_a_row_each() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/v1/digests"))
        .and(query_param("status", "draft"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([digest("draft")])))
        .expect(1)
        .mount(&server)
        .await;
    let context = context(&server.uri(), &server.uri(), false);
    super::run(
        &context,
        DigestCommand::List {
            status: Some("draft".into()),
        },
    )
    .await
    .expect("ok");
    let text = output(&context);
    assert!(
        text.contains("draft") && text.contains("@my_channel") && text.contains('7'),
        "{text}"
    );
}

#[tokio::test]
async fn show_prints_the_text_of_the_digest() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/v1/digests/7"))
        .respond_with(ResponseTemplate::new(200).set_body_json(digest("draft")))
        .mount(&server)
        .await;
    let context = context(&server.uri(), &server.uri(), false);
    super::run(&context, DigestCommand::Show { id: 7 })
        .await
        .expect("ok");
    let text = output(&context);
    assert!(
        text.contains("Digest 7 (draft)") && text.contains("# Дайджест"),
        "{text}"
    );
}

#[tokio::test]
async fn approve_publish_and_reject_post_to_their_routes() {
    let server = MockServer::start().await;
    for (action, status) in [
        ("approve", "approved"),
        ("publish", "approved"),
        ("reject", "rejected"),
    ] {
        Mock::given(method("POST"))
            .and(path(format!("/v1/digests/7/{action}")))
            .respond_with(ResponseTemplate::new(200).set_body_json(digest(status)))
            .expect(1)
            .mount(&server)
            .await;
    }
    for (command, word) in [
        (DigestCommand::Approve { id: 7 }, "approved"),
        (DigestCommand::Publish { id: 7 }, "approved"),
        (DigestCommand::Reject { id: 7 }, "rejected"),
    ] {
        let context = context(&server.uri(), &server.uri(), false);
        super::run(&context, command).await.expect("ok");
        assert!(output(&context).contains(&format!("Digest 7 is now {word}")));
    }
}

#[tokio::test]
async fn a_conflict_from_the_api_is_an_error_with_its_code() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(
            ResponseTemplate::new(409)
                .set_body_json(json!({ "code": "conflict", "message": "the digest is rejected" })),
        )
        .mount(&server)
        .await;
    let context = context(&server.uri(), &server.uri(), false);
    let error = super::run(&context, DigestCommand::Approve { id: 7 })
        .await
        .expect_err("an error");
    assert!(error.to_string().contains("rejected"));
}

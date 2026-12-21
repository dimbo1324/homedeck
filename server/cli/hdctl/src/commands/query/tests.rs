use serde_json::json;
use wiremock::matchers::{body_json, body_partial_json, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use crate::args::{AskArgs, RatingChoice, SearchArgs};
use crate::testkit::{context, output};

fn search_answer() -> serde_json::Value {
    json!({
        "tool": "search_messages", "truncated": false, "took_ms": 12,
        "result": {
            "hits": [{
                "chat_id": -1, "chat_title": "Bancos", "msg_id": 9, "date": "2026-12-20T10:00:00Z",
                "snippet": "abrir una «cuenta» sin residencia", "link": "https://t.me/uy_bancos/9", "kind": "text",
                "copies": 1, "copy_chats": 1, "score": 0.9
            }],
            "total_estimate": 40, "period": null, "took_ms": 12
        }
    })
}

#[tokio::test]
async fn search_calls_the_agents_tool_with_its_arguments() {
    let api = MockServer::start().await;
    let agent = MockServer::start().await;
    Mock::given(method("POST")).and(path("/v1/tools/search_messages"))
        .and(body_json(json!({ "args": { "query": "cuenta", "limit": 5, "period": "last week", "chats": ["@uy_bancos"] } })))
        .respond_with(ResponseTemplate::new(200).set_body_json(search_answer()))
        .expect(1)
        .mount(&agent).await;
    let context = context(&api.uri(), &agent.uri(), false);
    let args = SearchArgs {
        query: "cuenta".into(),
        period: Some("last week".into()),
        chat: Some("@uy_bancos".into()),
        limit: 5,
    };
    super::search(&context, args).await.expect("ok");
    let text = output(&context);
    assert!(
        text.contains("Bancos")
            && text.contains("https://t.me/uy_bancos/9")
            && text.contains("about 40"),
        "{text}"
    );
    assert!(api.received_requests().await.expect("recorded").is_empty());
}

#[tokio::test]
async fn an_empty_search_says_nothing_was_found() {
    let agent = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "tool": "search_messages", "truncated": false, "took_ms": 1,
            "result": { "hits": [], "total_estimate": 0, "period": null, "took_ms": 1 }
        })))
        .mount(&agent)
        .await;
    let context = context(&agent.uri(), &agent.uri(), false);
    super::search(
        &context,
        SearchArgs {
            query: "x".into(),
            period: None,
            chat: None,
            limit: 10,
        },
    )
    .await
    .expect("ok");
    assert!(output(&context).contains("Nothing found"));
}

#[tokio::test]
async fn ask_prints_the_answer_its_sources_and_a_warning_for_unverified_ones() {
    let agent = MockServer::start().await;
    Mock::given(method("POST")).and(path("/v1/ask")).and(body_partial_json(json!({ "question": "¿Cuánto?", "period": "month", "chats": ["@x"], "fresh": false })))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "conversation_id": "c1", "answer_id": 41, "answer_md": "Unos 30 días [1].",
            "citations": [{ "n": 1, "chat_id": -1, "msg_id": 3, "chat_title": "Docs", "date": "2026-12-01T10:00:00Z", "link": "https://t.me/docs/3", "snippet": "s" }],
            "unverified_citations": ["[7]"], "model": "smart", "cached": true, "tool_calls": 2, "took_ms": 900
        })))
        .expect(1)
        .mount(&agent).await;
    let context = context(&agent.uri(), &agent.uri(), false);
    super::ask(
        &context,
        AskArgs {
            question: "¿Cuánto?".into(),
            period: Some("month".into()),
            chat: Some("@x".into()),
        },
    )
    .await
    .expect("ok");
    let text = output(&context);
    assert!(
        text.contains("Unos 30 días [1].")
            && text.contains("Sources:")
            && text.contains("[1] Docs")
    );
    assert!(
        text.contains("https://t.me/docs/3")
            && text.contains("cites [7]")
            && text.contains("cached")
            && text.contains("answer 41"),
        "{text}"
    );
}

#[tokio::test]
async fn rate_posts_the_choice_to_the_answers_route_and_says_what_it_is_now() {
    for (choice, wire, reply, expected) in [
        (
            RatingChoice::Up,
            "up",
            json!("up"),
            "Answer 41 is rated up.",
        ),
        (
            RatingChoice::Down,
            "down",
            json!("down"),
            "Answer 41 is rated down.",
        ),
        (
            RatingChoice::Withdraw,
            "none",
            json!(null),
            "Answer 41 has no rating.",
        ),
    ] {
        let agent = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/v1/answers/41/rating"))
            .and(body_json(json!({ "rating": wire })))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_json(json!({ "answer_id": 41, "rating": reply })),
            )
            .expect(1)
            .mount(&agent)
            .await;
        let context = context(&agent.uri(), &agent.uri(), false);
        super::rate(&context, 41, choice).await.expect("ok");
        assert_eq!(output(&context).trim(), expected);
    }
}

#[tokio::test]
async fn rating_an_unknown_answer_is_an_error_not_a_silent_success() {
    let agent = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/answers/9/rating"))
        .respond_with(
            ResponseTemplate::new(404).set_body_json(
                json!({ "code": "not_found", "message": "there is no such answer" }),
            ),
        )
        .mount(&agent)
        .await;
    let context = context(&agent.uri(), &agent.uri(), false);
    assert!(super::rate(&context, 9, RatingChoice::Up).await.is_err());
}

#[tokio::test]
async fn hot_accepts_an_array_or_an_items_object() {
    let item = json!({ "item_type": "thread", "item_id": "1", "title": "Cédula", "score": 4.5, "messages": 30, "authors": 9, "chats": ["Docs"], "z_trend": null, "sample_links": [] });
    for result in [json!([item.clone()]), json!({ "items": [item.clone()] })] {
        let agent = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/v1/tools/hot_topics"))
            .and(body_json(json!({ "args": { "period": "day" } })))
            .respond_with(ResponseTemplate::new(200).set_body_json(
                json!({ "tool": "hot_topics", "result": result, "truncated": false, "took_ms": 3 }),
            ))
            .expect(1)
            .mount(&agent)
            .await;
        let context = context(&agent.uri(), &agent.uri(), false);
        super::hot(&context, "day").await.expect("ok");
        let text = output(&context);
        assert!(text.contains("Cédula") && text.contains("4.50"), "{text}");
    }
}

#[tokio::test]
async fn hot_with_nothing_or_a_bad_period() {
    let agent = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(200).set_body_json(
            json!({ "tool": "hot_topics", "result": [], "truncated": false, "took_ms": 1 }),
        ))
        .mount(&agent)
        .await;
    let context = context(&agent.uri(), &agent.uri(), false);
    super::hot(&context, "week").await.expect("ok");
    assert!(output(&context).contains("No hot topics"));
    let error = super::hot(&context, "year").await.expect_err("an error");
    assert_eq!(error.exit_code(), 2);
    assert_eq!(agent.received_requests().await.expect("recorded").len(), 1);
}

#[tokio::test]
async fn json_mode_keeps_the_whole_tool_envelope() {
    let agent = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(200).set_body_json(search_answer()))
        .mount(&agent)
        .await;
    let context = context(&agent.uri(), &agent.uri(), true);
    super::search(
        &context,
        SearchArgs {
            query: "x".into(),
            period: None,
            chat: None,
            limit: 1,
        },
    )
    .await
    .expect("ok");
    assert!(output(&context).contains("\"tool\": \"search_messages\""));
}

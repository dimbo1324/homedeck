use pretty_assertions::assert_eq;
use serde_json::json;
use server_common::selfcheck::CHAT_ID;
use wiremock::matchers::{body_json, body_partial_json, header, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::{ask, purge, search, status, the_chat};
use crate::check::fixtures::{
    ask_answer, chat_list, empty_list, hit, mount_json, purged, search_answer,
    status as status_json,
};
use crate::testkit::{TOKEN, client};

#[tokio::test]
async fn the_status_is_read_with_the_bearer_token() {
    let api = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/v1/status"))
        .and(header("authorization", format!("Bearer {TOKEN}").as_str()))
        .respond_with(ResponseTemplate::new(200).set_body_json(status_json("up", 0)))
        .expect(1)
        .mount(&api)
        .await;
    let report = status(&client(&api.uri(), &api.uri()))
        .await
        .expect("a report");
    assert_eq!(report.services.len(), 2);
}

#[tokio::test]
async fn the_chat_is_found_by_its_reserved_id_among_the_others() {
    let api = MockServer::start().await;
    mount_json(&api, "GET", "/v1/chats", chat_list(5, false)).await;
    let chat = the_chat(&client(&api.uri(), &api.uri()))
        .await
        .expect("a list")
        .expect("the chat");
    assert_eq!(chat.chat_id, Some(CHAT_ID));
    assert_eq!(chat.messages, 5);
}

#[tokio::test]
async fn without_the_chat_in_the_list_there_is_none() {
    let api = MockServer::start().await;
    mount_json(&api, "GET", "/v1/chats", empty_list()).await;
    assert!(
        the_chat(&client(&api.uri(), &api.uri()))
            .await
            .expect("a list")
            .is_none()
    );
}

#[tokio::test]
async fn the_purge_sends_confirm_and_no_id() {
    let api = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/selfcheck/purge"))
        .and(body_json(json!({ "confirm": true })))
        .respond_with(ResponseTemplate::new(200).set_body_json(purged(12)))
        .expect(1)
        .mount(&api)
        .await;
    let result = purge(&client(&api.uri(), &api.uri()))
        .await
        .expect("a result");
    assert_eq!(result.total, 12);
    assert_eq!(result.removed[0].table, "messages");
}

#[tokio::test]
async fn the_search_is_limited_to_the_invented_chat_and_goes_to_the_agent() {
    let api = MockServer::start().await;
    let agent = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/tools/search_messages"))
        .and(body_partial_json(json!({ "args": {
            "query": "cédula", "chats": [CHAT_ID.to_string()], "hide_duplicates": false
        } })))
        .respond_with(ResponseTemplate::new(200).set_body_json(search_answer(&[hit(CHAT_ID, 4)])))
        .expect(1)
        .mount(&agent)
        .await;
    let page = search(&client(&api.uri(), &agent.uri()), "cédula")
        .await
        .expect("a page");
    assert_eq!(page.hits[0].msg_id, 4);
    assert!(api.received_requests().await.expect("recorded").is_empty());
}

#[tokio::test]
async fn the_question_is_limited_to_the_chat_and_skips_the_cache() {
    let api = MockServer::start().await;
    let agent = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/ask"))
        .and(body_partial_json(
            json!({ "chats": [CHAT_ID.to_string()], "fresh": true }),
        ))
        .respond_with(ResponseTemplate::new(200).set_body_json(ask_answer(&[(CHAT_ID, 6)])))
        .expect(1)
        .mount(&agent)
        .await;
    let answer = ask(&client(&api.uri(), &agent.uri()), "a question")
        .await
        .expect("an answer");
    assert_eq!(answer.citations[0].msg_id, 6);
}

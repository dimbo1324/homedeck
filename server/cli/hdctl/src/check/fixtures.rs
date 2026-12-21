//! Answers of the control API and the agent, as the tests of the check serve them.

use serde_json::{Value, json};
use server_common::selfcheck::CHAT_ID;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::steps::Timing;
use std::time::Duration;

pub(crate) fn quick() -> Timing {
    Timing {
        index_wait: Duration::from_millis(300),
        search_wait: Duration::from_millis(300),
        drain_wait: Duration::from_millis(200),
        poll: Duration::from_millis(20),
        settle: Duration::from_millis(5),
    }
}

pub(crate) fn status(indexer_state: &str, pending: u64) -> Value {
    json!({
        "at": "2026-12-21T20:00:00Z", "uptime_s": 7200,
        "services": [
            { "service": "indexer", "last_heartbeat": "2026-12-21T19:59:50Z", "state": indexer_state },
            { "service": "agent", "last_heartbeat": "2026-12-21T19:59:50Z", "state": "up" }
        ],
        "collector": null, "collector_seen_at": null,
        "queues": [{ "stream": "MSG", "consumer": "analytics", "pending": pending, "ack_pending": 0, "redelivered": 0 }],
        "disk": null,
        "gpu": { "holder": null, "night_window": "01:00-07:00", "in_night_window": false },
        "last_wake": null, "failed_jobs_24h": 0
    })
}

pub(crate) fn chat_list(messages: i64, local_only: bool) -> Value {
    json!([{
        "reference": CHAT_ID.to_string(), "name": null, "chat_id": CHAT_ID, "title": "HomeDeck selfcheck",
        "username": null, "kind": null, "enabled": true, "local_only": local_only, "tags": [],
        "lang_hint": null, "messages": messages, "first_at": null, "last_at": null,
        "phase": null, "paused": false, "lag_s": null, "resolution": null
    }])
}

pub(crate) fn empty_list() -> Value {
    json!([{
        "reference": "@someone_else", "name": null, "chat_id": -1001, "title": "Another",
        "username": null, "kind": null, "enabled": true, "local_only": false, "tags": [],
        "lang_hint": null, "messages": 40, "first_at": null, "last_at": null,
        "phase": null, "paused": false, "lag_s": null, "resolution": null
    }])
}

pub(crate) fn hit(chat_id: i64, msg_id: i64) -> Value {
    json!({
        "chat_id": chat_id, "chat_title": "HomeDeck selfcheck", "msg_id": msg_id,
        "date": "2001-02-10T12:00:00Z", "snippet": "a «snippet»", "link": null, "kind": "text",
        "copies": 1, "copy_chats": 1, "score": 0.5
    })
}

pub(crate) fn search_answer(hits: &[Value]) -> Value {
    json!({
        "tool": "search_messages", "truncated": false, "took_ms": 3,
        "result": { "hits": hits, "total_estimate": hits.len(), "period": null, "took_ms": 3 }
    })
}

pub(crate) fn ask_answer(citations: &[(i64, i64)]) -> Value {
    let cites: Vec<Value> = citations
        .iter()
        .enumerate()
        .map(|(index, (chat_id, msg_id))| {
            json!({
                "n": index + 1, "chat_id": chat_id, "msg_id": msg_id, "chat_title": "HomeDeck selfcheck",
                "date": "2001-03-15T15:10:00Z", "link": null, "snippet": "s"
            })
        })
        .collect();
    json!({
        "conversation_id": "c1", "answer_id": 7, "answer_md": "Three days, and no fee [1].",
        "citations": cites, "unverified_citations": [], "model": "gemini-2.5-flash",
        "cached": false, "tool_calls": 2, "took_ms": 1500
    })
}

pub(crate) fn purged(total: u64) -> Value {
    if total == 0 {
        json!({ "removed": [], "total": 0 })
    } else {
        json!({ "removed": [{ "table": "messages", "rows": total }], "total": total })
    }
}

pub(crate) async fn mount_json(server: &MockServer, verb: &str, route: &str, body: Value) {
    Mock::given(method(verb))
        .and(path(route))
        .respond_with(ResponseTemplate::new(200).set_body_json(body))
        .mount(server)
        .await;
}

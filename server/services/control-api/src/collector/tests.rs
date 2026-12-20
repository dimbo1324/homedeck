use axum::http::StatusCode;
use serde_json::json;
use server_common::ctl::CollectorStatus;
use server_common::events::Envelope;

use super::{decode, refusal, request_for};
use crate::auth::Caller;

fn status_json() -> serde_json::Value {
    json!({
        "at": "2026-05-01T10:00:00Z",
        "run_state": "running",
        "chats": [],
        "disk": null,
        "flood_waits": [],
        "warnings": [],
        "library": [{ "reference": "@a", "status": "found", "chat_id": 7 }],
        "library_synced": true
    })
}

#[test]
fn a_collector_refusal_maps_to_the_matching_http_status() {
    assert_eq!(
        refusal("not_found", "no such chat").status(),
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        refusal("bad_request", "x").status(),
        StatusCode::BAD_REQUEST
    );
    assert_eq!(refusal("invalid", "x").status(), StatusCode::BAD_REQUEST);
}

#[test]
fn any_other_refusal_is_a_conflict_that_keeps_the_collectors_code() {
    let failure = refusal("need_login", "sign in first");
    assert_eq!(failure.status(), StatusCode::CONFLICT);
    assert_eq!(failure.code(), "conflict");
    assert!(failure.message().contains("need_login"));
    assert!(failure.message().contains("sign in first"));
}

#[test]
fn a_bare_status_payload_is_decoded() {
    let status = decode(status_json().to_string().as_bytes()).expect("a status");
    assert_eq!(status.run_state, "running");
    assert_eq!(status.library[0].chat_id, Some(7));
}

#[test]
fn an_enveloped_status_payload_is_decoded_too() {
    let status: CollectorStatus = serde_json::from_value(status_json()).expect("a status");
    let envelope = Envelope::new("evt.collector.status", "collector", status);
    let bytes = envelope.encode().expect("encoded");
    assert_eq!(decode(&bytes).expect("a status").run_state, "running");
}

#[test]
fn garbage_is_not_a_status() {
    assert!(decode(b"not json").is_none());
    assert!(decode(b"{}").is_none());
}

#[test]
fn a_request_carries_the_actor_and_nothing_else() {
    let caller = Caller {
        actor: "tg:42".into(),
        channel: "bot".into(),
    };
    let request = request_for(&caller);
    assert_eq!(request.actor, "tg:42");
    assert!(
        request.chat_id.is_none()
            && request.phone.is_none()
            && request.code.is_none()
            && request.password.is_none()
    );
    assert!(!request.repair);
}

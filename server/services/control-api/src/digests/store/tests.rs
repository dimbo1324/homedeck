use axum::http::StatusCode;
use serde_json::{Value, json};
use server_common::events::DigestStatus;
use server_db::to_db;

use super::DigestRow;

fn row(status: &str, items: Value) -> DigestRow {
    let at = to_db("2026-12-14T10:00:00Z".parse().expect("an instant"));
    DigestRow {
        id: 7,
        period_from: to_db("2026-12-07T10:00:00Z".parse().expect("an instant")),
        period_to: at,
        target_chat: "@my_channel".into(),
        status: status.into(),
        content_md: Some("# t".into()),
        items,
        model: Some("smart".into()),
        schedule: None,
        requested_by: "scheduler".into(),
        created_at: at,
        decided_at: None,
        decided_by: None,
        publish_at: None,
        published_ids: vec![1, 2],
        telegraph_url: None,
        error: None,
    }
}

#[test]
fn every_status_word_is_understood() {
    for (word, status) in [
        ("building", DigestStatus::Building),
        ("draft", DigestStatus::Draft),
        ("approved", DigestStatus::Approved),
        ("published", DigestStatus::Published),
        ("rejected", DigestStatus::Rejected),
        ("failed", DigestStatus::Failed),
    ] {
        assert_eq!(row(word, json!([])).status(), Some(status));
    }
    assert_eq!(row("limbo", json!([])).status(), None);
}

#[test]
fn items_missing_optional_fields_get_defaults() {
    let items = row("draft", json!([{ "no": 1, "title": "T" }])).items();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].no, 1);
    assert_eq!(items[0].title, "T");
    assert!(items[0].body.is_empty() && items[0].links.is_empty() && !items[0].removed);
    assert_eq!(items[0].score, 0.0);
}

#[test]
fn an_unreadable_item_is_skipped_and_the_rest_survive() {
    let items = row("draft", json!([{ "title": "no number" }, { "no": 2, "title": "ok" }, "junk"])).items();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].no, 2);
}

#[test]
fn items_that_are_not_an_array_read_as_none() {
    assert!(row("draft", json!({ "no": 1 })).items().is_empty());
    assert!(row("draft", Value::Null).items().is_empty());
}

#[test]
fn the_view_carries_the_rows_fields() {
    let view = row("draft", json!([{ "no": 1, "title": "T", "removed": true }])).view().expect("a view");
    assert_eq!(view.id, 7);
    assert_eq!(view.status, DigestStatus::Draft);
    assert_eq!(view.target, "@my_channel");
    assert_eq!(view.published_ids, vec![1, 2]);
    assert!(view.items[0].removed);
    assert_eq!(view.model.as_deref(), Some("smart"));
    assert!(view.decided_at.is_none());
}

#[test]
fn a_row_with_an_unknown_status_is_an_internal_error_not_a_panic() {
    let failure = row("limbo", json!([])).view().expect_err("a failure");
    assert_eq!(failure.status(), StatusCode::INTERNAL_SERVER_ERROR);
}

use serde_json::json;

use super::*;

#[test]
fn a_caller_that_may_read_everything_sees_every_digest() {
    assert!(digest_visible(&Access::All, &json!([{ "chat_ids": [3] }])));
    assert!(digest_visible(&Access::All, &json!([])));
}

#[test]
fn a_digest_is_shown_when_all_the_chats_behind_it_are_readable() {
    let access = Access::Only(vec![1, 2]);
    assert!(digest_visible(
        &access,
        &json!([{ "chat_ids": [1] }, { "chat_ids": [1, 2] }])
    ));
}

#[test]
fn a_digest_with_one_unreadable_chat_is_withheld() {
    let access = Access::Only(vec![1, 2]);
    assert!(!digest_visible(
        &access,
        &json!([{ "chat_ids": [1] }, { "chat_ids": [1, 3] }])
    ));
}

#[test]
fn a_digest_that_records_no_chats_cannot_be_vouched_for() {
    let access = Access::Only(vec![1]);
    assert!(!digest_visible(
        &access,
        &json!([{ "title": "no chats here" }])
    ));
    assert!(!digest_visible(&access, &json!([{ "chat_ids": [] }])));
    assert!(!digest_visible(&access, &json!([{ "chat_ids": ["x"] }])));
}

#[test]
fn a_digest_without_items_has_nothing_to_hide() {
    assert!(digest_visible(&Access::Only(vec![]), &json!([])));
    assert!(digest_visible(&Access::Only(vec![]), &json!(null)));
}

#[test]
fn nobody_can_read_anything_when_no_chat_is_readable() {
    assert!(!digest_visible(
        &Access::Only(vec![]),
        &json!([{ "chat_ids": [1] }])
    ));
}

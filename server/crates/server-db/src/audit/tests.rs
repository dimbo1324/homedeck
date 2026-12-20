use serde_json::json;

use super::*;

#[test]
fn secret_looking_keys_are_redacted_at_any_depth_whatever_their_case() {
    let redacted = redact_params(json!({
        "Password": "hunter2",
        "phone": "+598 99 123 456",
        "code": "12345",
        "api_hash": "abc",
        "access_token": "t",
        "ok": 1,
        "nested": { "invite_hash": "zzz", "keep": "yes", "list": [{ "Phone": "1" }, { "n": 2 }] }
    }));
    assert_eq!(redacted["Password"], "<redacted>");
    assert_eq!(redacted["phone"], "<redacted>");
    assert_eq!(redacted["code"], "<redacted>");
    assert_eq!(redacted["api_hash"], "<redacted>");
    assert_eq!(redacted["access_token"], "<redacted>");
    assert_eq!(redacted["ok"], 1);
    assert_eq!(redacted["nested"]["invite_hash"], "<redacted>");
    assert_eq!(redacted["nested"]["keep"], "yes");
    assert_eq!(redacted["nested"]["list"][0]["Phone"], "<redacted>");
    assert_eq!(redacted["nested"]["list"][1]["n"], 2);
}

#[test]
fn a_key_that_merely_contains_hash_is_redacted_too() {
    let redacted = redact_params(json!({ "text_hash": 5 }));
    assert_eq!(redacted["text_hash"], "<redacted>");
}

#[test]
fn values_that_are_not_objects_pass_through() {
    assert_eq!(redact_params(json!("a string")), json!("a string"));
    assert_eq!(redact_params(json!(null)), json!(null));
    assert_eq!(redact_params(json!([1, "two"])), json!([1, "two"]));
}

#[test]
fn a_secret_value_that_is_itself_an_object_is_replaced_whole() {
    let redacted = redact_params(json!({ "token": { "inner": "x" } }));
    assert_eq!(redacted["token"], "<redacted>");
}

use serde::Deserialize;
use serde_json::json;

use super::*;

#[derive(Deserialize, Default, Debug)]
#[serde(default)]
struct Probe {
    #[serde(deserialize_with = "flex_i64")]
    a: Option<i64>,
    #[serde(deserialize_with = "flex_usize")]
    b: Option<usize>,
    #[serde(deserialize_with = "flex_string")]
    c: Option<String>,
    #[serde(deserialize_with = "flex_strings")]
    d: Vec<String>,
    #[serde(deserialize_with = "flex_bool")]
    e: Option<bool>,
}

fn probe(value: serde_json::Value) -> Result<Probe> {
    parse(value)
}

#[test]
fn no_arguments_at_all_are_an_empty_object() {
    let parsed = probe(serde_json::Value::Null).unwrap();
    assert_eq!(parsed.a, None);
    assert!(parsed.d.is_empty());
}

#[test]
fn numbers_may_be_written_as_text_or_as_whole_floats() {
    assert_eq!(probe(json!({ "a": "12" })).unwrap().a, Some(12));
    assert_eq!(probe(json!({ "a": -5 })).unwrap().a, Some(-5));
    assert_eq!(probe(json!({ "a": 12.0 })).unwrap().a, Some(12));
    assert_eq!(probe(json!({ "a": "" })).unwrap().a, None);
    assert_eq!(probe(json!({ "a": null })).unwrap().a, None);
    assert!(probe(json!({ "a": 12.5 })).is_err());
    assert!(probe(json!({ "a": "twelve" })).is_err());
    assert!(probe(json!({ "a": [1] })).is_err());
}

#[test]
fn a_count_is_never_negative() {
    assert_eq!(probe(json!({ "b": "7" })).unwrap().b, Some(7));
    assert!(probe(json!({ "b": -1 })).is_err());
}

#[test]
fn a_number_is_accepted_where_a_string_is_asked() {
    assert_eq!(
        probe(json!({ "c": -1001 })).unwrap().c.as_deref(),
        Some("-1001")
    );
    assert_eq!(probe(json!({ "c": "x" })).unwrap().c.as_deref(), Some("x"));
    assert!(probe(json!({ "c": true })).is_err());
}

#[test]
fn one_value_is_accepted_where_a_list_is_asked() {
    assert_eq!(probe(json!({ "d": "one" })).unwrap().d, ["one"]);
    assert_eq!(probe(json!({ "d": ["a", 1] })).unwrap().d, ["a", "1"]);
    assert!(probe(json!({ "d": [true] })).is_err());
    assert!(probe(json!({ "d": { "a": 1 } })).is_err());
}

#[test]
fn a_flag_may_be_a_word() {
    assert_eq!(probe(json!({ "e": true })).unwrap().e, Some(true));
    assert_eq!(probe(json!({ "e": "Yes" })).unwrap().e, Some(true));
    assert_eq!(probe(json!({ "e": "no" })).unwrap().e, Some(false));
    assert!(probe(json!({ "e": "maybe" })).is_err());
}

#[test]
fn a_bad_argument_is_an_invalid_arguments_error() {
    let error = probe(json!({ "a": "x" })).unwrap_err();
    assert!(matches!(error, ToolError::InvalidArgs(_)));
    assert_eq!(error.code(), "bad_request");
}

#[test]
fn a_limit_is_kept_in_its_bounds() {
    assert_eq!(bounded(None, 20, 1, 50), 20);
    assert_eq!(bounded(Some(0), 20, 1, 50), 1);
    assert_eq!(bounded(Some(500), 20, 1, 50), 50);
    assert_eq!(bounded(Some(7), 20, 1, 50), 7);
}

fn target(value: serde_json::Value) -> Result<Target> {
    parse::<MessageRef>(value)?.target()
}

#[test]
fn a_message_is_named_by_its_marker_in_any_of_its_written_forms() {
    for written in [
        "c:-1001234567890:4821",
        "[c:-1001234567890:4821]",
        "-1001234567890:4821",
    ] {
        match target(json!({ "ref": written })).unwrap() {
            Target::Marker { chat_id, msg_id } => {
                assert_eq!((chat_id, msg_id), (-1001234567890, 4821), "{written}")
            }
            Target::Named { .. } => panic!("{written}"),
        }
    }
}

#[test]
fn a_message_is_named_by_chat_and_id_as_text_or_number() {
    match target(json!({ "chat": "@uy_bancos", "msg_id": "12" })).unwrap() {
        Target::Named { chat, msg_id } => assert_eq!((chat.as_str(), msg_id), ("@uy_bancos", 12)),
        Target::Marker { .. } => panic!("expected a named target"),
    }
    assert!(matches!(
        target(json!({ "chat": -1001, "msg_id": 3 })).unwrap(),
        Target::Named { .. }
    ));
}

#[test]
fn a_message_that_is_not_named_properly_is_refused() {
    assert!(target(json!({})).is_err());
    assert!(target(json!({ "chat": "x" })).is_err());
    assert!(target(json!({ "ref": "c:abc:1" })).is_err());
    assert!(target(json!({ "ref": "nonsense" })).is_err());
}

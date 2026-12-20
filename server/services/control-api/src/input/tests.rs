use axum::body::Bytes;
use axum::http::StatusCode;
use serde::Deserialize;
use serde_json::json;

use super::{
    body_confirm, clean_lang, clean_name, clean_reference, clean_tags, clip, optional_json,
    require_confirm, sanitize_for_audit,
};

#[test]
fn only_a_json_object_with_confirm_true_confirms() {
    assert!(body_confirm(br#"{"confirm": true}"#));
    assert!(body_confirm(br#"{"confirm": true, "percent": 10}"#));
    assert!(!body_confirm(br#"{"confirm": false}"#));
    assert!(!body_confirm(br#"{}"#));
    assert!(!body_confirm(b""));
    assert!(!body_confirm(b"[]"));
    assert!(!body_confirm(br#"{"confirm": "yes"}"#));
    assert!(!body_confirm(b"not json"));
}

#[test]
fn requiring_a_confirmation_yields_409_confirmation_required() {
    assert!(require_confirm(true, "x").is_ok());
    let failure = require_confirm(false, "trimming the archive").expect_err("a failure");
    assert_eq!(failure.status(), StatusCode::CONFLICT);
    assert_eq!(failure.code(), "confirmation_required");
}

#[derive(Debug, Default, Deserialize, PartialEq)]
struct Options {
    days: Option<u32>,
}

#[test]
fn an_optional_body_may_be_empty_or_blank() {
    assert_eq!(
        optional_json::<Options>(&Bytes::new()).expect("defaults"),
        Options::default()
    );
    assert_eq!(
        optional_json::<Options>(&Bytes::from_static(b"  \n")).expect("defaults"),
        Options::default()
    );
    assert_eq!(
        optional_json::<Options>(&Bytes::from_static(br#"{"days": 3}"#)).expect("parsed"),
        Options { days: Some(3) }
    );
}

#[test]
fn a_bad_optional_body_is_a_400_that_does_not_echo_it() {
    let failure = optional_json::<Options>(&Bytes::from_static(br#"{"days": "secret-value"}"#))
        .expect_err("a failure");
    assert_eq!(failure.status(), StatusCode::BAD_REQUEST);
    assert!(!failure.message().contains("secret-value"));
}

#[test]
fn clip_cuts_on_characters_not_bytes() {
    assert_eq!(clip("привет мир", 6), "привет");
    assert_eq!(clip("abc", 10), "abc");
    assert_eq!(clip("", 3), "");
}

#[test]
fn references_are_trimmed_and_checked() {
    assert_eq!(
        clean_reference("  @uy_bancos ").expect("valid"),
        "@uy_bancos"
    );
    assert!(clean_reference("   ").is_err());
    assert!(clean_reference(&"a".repeat(513)).is_err());
    assert!(clean_reference("@a\u{7}b").is_err());
    assert!(clean_reference(&"a".repeat(512)).is_ok());
}

#[test]
fn tags_are_lowercased_deduplicated_and_limited() {
    let tags = clean_tags(vec![
        " Banks ".into(),
        "banks".into(),
        "".into(),
        "uy-docs".into(),
        "a.b_c".into(),
    ])
    .expect("valid");
    assert_eq!(tags, ["banks", "uy-docs", "a.b_c"]);
    assert!(clean_tags(vec!["bad tag".into()]).is_err());
    assert!(clean_tags(vec!["x".repeat(41)]).is_err());
    assert!(clean_tags((0..21).map(|n| format!("t{n}")).collect()).is_err());
    assert!(clean_tags((0..20).map(|n| format!("t{n}")).collect()).is_ok());
}

#[test]
fn language_hints_are_short_alphabetic_codes() {
    assert_eq!(clean_lang(None).expect("none"), None);
    assert_eq!(clean_lang(Some("  ".into())).expect("none"), None);
    assert_eq!(
        clean_lang(Some("ES".into())).expect("valid"),
        Some("es".into())
    );
    assert_eq!(
        clean_lang(Some("pt-BR".into())).expect("valid"),
        Some("pt-br".into())
    );
    assert!(clean_lang(Some("english-us-long".into())).is_err());
    assert!(clean_lang(Some("e1".into())).is_err());
}

#[test]
fn names_are_trimmed_and_checked() {
    assert_eq!(clean_name(None).expect("none"), None);
    assert_eq!(clean_name(Some("  ".into())).expect("none"), None);
    assert_eq!(
        clean_name(Some(" Bancos UY ".into())).expect("valid"),
        Some("Bancos UY".into())
    );
    assert!(clean_name(Some("x".repeat(121))).is_err());
    assert!(clean_name(Some("a\nb".into())).is_err());
}

#[test]
fn audit_copies_hide_invitation_links_at_any_depth() {
    let body = json!({
        "reference": "https://t.me/+AbCdEfGh123",
        "nested": { "list": ["see t.me/joinchat/XYZ", "fine"] },
        "name": "Bancos",
    });
    let clean = sanitize_for_audit(body);
    assert_eq!(clean["reference"], "t.me/+…");
    assert_eq!(clean["nested"]["list"][0], "t.me/+…");
    assert_eq!(clean["nested"]["list"][1], "fine");
    assert_eq!(clean["name"], "Bancos");
    assert!(!clean.to_string().contains("AbCdEfGh123"));
}

#[test]
fn audit_copies_clip_long_strings_and_keep_other_values() {
    let clean =
        sanitize_for_audit(json!({ "text": "x".repeat(900), "n": 5, "ok": true, "none": null }));
    assert_eq!(
        clean["text"].as_str().expect("a string").chars().count(),
        500
    );
    assert_eq!(clean["n"], 5);
    assert_eq!(clean["ok"], true);
    assert!(clean["none"].is_null());
}

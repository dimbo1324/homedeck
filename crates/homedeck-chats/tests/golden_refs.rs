//! Reference parsing against the `refs` golden set.

mod support;

use homedeck_chats::refs::{RefKind, display_ref, identity_of, parse_ref};
use serde_json::Value;

fn kind_name(kind: RefKind) -> &'static str {
    kind.as_str()
}

#[test]
fn parse_ref_matches_chatimport() {
    let index = support::index("refs");
    let rows = support::rows(&index, "parse_ref");
    assert!(rows.len() > 60);
    let mut differences = Vec::new();
    for row in rows {
        let input = row["input"].as_str().expect("input");
        let expected = &row["expected"];
        let parsed = parse_ref(input);
        if input == "-1001234567890123456789" {
            differences.push(input);
            assert_eq!(
                parsed.kind(),
                RefKind::Title,
                "beyond 64 bits is a title here"
            );
            continue;
        }
        assert_eq!(kind_name(parsed.kind()), expected["kind"], "{input:?}");
        assert_eq!(Value::from(parsed.value()), expected["value"], "{input:?}");
        assert_eq!(
            Value::from(parsed.number()),
            expected["number"],
            "{input:?}"
        );
        assert_eq!(
            Value::from(parsed.identity()),
            expected["identity"],
            "{input:?}"
        );
        assert_eq!(
            Value::from(parsed.username()),
            expected["username"],
            "{input:?}"
        );
        assert_eq!(
            Value::from(display_ref(input, false)),
            expected["display_ref"],
            "{input:?}"
        );
        assert_eq!(
            Value::from(display_ref(input, true)),
            expected["display_ref_digest"],
            "{input:?}"
        );
    }
    assert_eq!(differences.len(), 1);
}

#[test]
fn two_refs_naming_the_same_chat_have_the_same_identity() {
    let same = [
        "@Example_Group",
        "t.me/example_group",
        "https://telegram.me/EXAMPLE_GROUP?x=1",
        "HTTPS://www.T.ME/example_group/123#top",
    ];
    for reference in same {
        assert_eq!(identity_of(reference), "@example_group", "{reference}");
    }
    assert_ne!(identity_of("@example_group"), identity_of("@example_other"));
    assert_eq!(
        identity_of("t.me/c/1234567890/55"),
        identity_of("-1001234567890")
    );
}

#[test]
fn an_invite_hash_is_never_displayed_beyond_three_characters() {
    let hash = "AbCdEfGh123";
    for reference in [
        format!("t.me/+{hash}"),
        format!("https://t.me/joinchat/{hash}"),
    ] {
        let shown = display_ref(&reference, false);
        assert_eq!(shown, "t.me/+AbC...");
        assert!(!shown.contains("dEf"));
        assert!(display_ref(&reference, true).starts_with("t.me/+AbC...#"));
        let debug = format!("{:?}", parse_ref(&reference));
        assert!(!debug.contains("dEfGh"), "{debug}");
        assert!(debug.contains("AbC..."), "{debug}");
    }
}

#[test]
fn a_superscript_digit_after_c_is_a_title_where_python_raises() {
    let parsed = parse_ref("t.me/c/\u{B2}");
    assert_eq!(parsed.kind(), RefKind::Title);
    assert_eq!(parsed.value(), "t.me/c/\u{B2}");
}

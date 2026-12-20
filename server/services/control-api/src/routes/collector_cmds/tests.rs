use axum::http::StatusCode;
use server_common::ctl::CollectorReply;

use super::{accepted, clean_phone};

#[test]
fn phone_numbers_are_reduced_to_plus_and_digits() {
    for (given, expected) in [
        ("+598 99 123 456", "+59899123456"),
        ("598-99-123-456", "+59899123456"),
        ("(598) 99123456", "+59899123456"),
        ("+1 202 555 0100", "+12025550100"),
    ] {
        assert_eq!(clean_phone(given).expect("valid"), expected);
    }
}

#[test]
fn numbers_with_other_characters_or_odd_lengths_are_refused() {
    for bad in [
        "",
        "123456",
        "+1234567890123456",
        "call me",
        "+598 99 12x 456",
        "+598;99123456",
        "tel:+59899123456",
    ] {
        let failure = clean_phone(bad).expect_err("refused");
        assert_eq!(failure.status(), StatusCode::BAD_REQUEST, "{bad}");
        assert!(
            !failure.message().contains(bad) || bad.is_empty(),
            "the number is not echoed"
        );
    }
}

#[test]
fn an_accepted_reply_names_the_chat_count_when_the_collector_gave_one() {
    assert_eq!(
        accepted(CollectorReply::Chats { count: 3 })
            .detail
            .as_deref(),
        Some("3 chats")
    );
    assert_eq!(accepted(CollectorReply::Done).detail, None);
    assert!(accepted(CollectorReply::Done).accepted);
}

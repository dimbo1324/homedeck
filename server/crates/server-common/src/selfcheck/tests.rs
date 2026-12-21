use pretty_assertions::assert_eq;

use super::*;

#[test]
fn the_reserved_id_is_below_everything_telegram_can_issue() {
    const LOWEST_MARKED_CHANNEL_ID: i64 = -1_000_000_000_000 - (1_i64 << 52);
    const { assert!(CHAT_ID < LOWEST_MARKED_CHANNEL_ID) };
    const { assert!(CHAT_ID < 0, "a group id is negative, a user's positive") };
}

#[test]
fn the_folder_is_named_like_every_chat_folder_of_the_archive() {
    assert_eq!(folder_name(), "homedeck_selfcheck_-9000000000000001");
}

#[test]
fn only_the_reserved_id_is_reserved() {
    assert!(is_reserved(CHAT_ID));
    assert!(!is_reserved(CHAT_ID + 1));
    assert!(!is_reserved(-1_001_234_567_890));
    assert!(!is_reserved(0));
}

#[test]
fn the_slug_is_a_valid_folder_prefix_and_the_title_is_not_a_secret() {
    assert!(
        SLUG.chars()
            .all(|c| c.is_ascii_lowercase() || c == '_' || c == '-')
    );
    const { assert!(MESSAGES > 0) };
}

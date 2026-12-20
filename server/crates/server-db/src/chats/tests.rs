use pretty_assertions::assert_eq;
use proptest::prelude::*;

use super::*;

#[test]
fn every_way_of_writing_a_public_chat_normalises_to_its_username() {
    for written in [
        "@Name",
        "name",
        "NAME",
        "t.me/name",
        "https://t.me/Name",
        "https://t.me/name/",
        "http://telegram.me/Name",
        "  @name  ",
    ] {
        assert_eq!(normalize_reference(written), "name", "{written}");
    }
}

#[test]
fn an_invitation_keeps_its_hash_and_its_case() {
    assert_eq!(normalize_reference("https://t.me/+AbCdEf"), "+AbCdEf");
    assert_eq!(normalize_reference("t.me/joinchat/XyZ123"), "+XyZ123");
    assert_eq!(normalize_reference("+AbCdEf"), "+AbCdEf");
}

#[test]
fn a_number_stays_a_number() {
    assert_eq!(normalize_reference("-1001234567890"), "-1001234567890");
}

#[test]
fn the_display_form_never_carries_an_invitation_hash() {
    for written in [
        "https://t.me/+SecretHash99",
        "t.me/joinchat/SecretHash99",
        "+SecretHash99",
    ] {
        let shown = display_reference(written);
        assert_eq!(shown, "https://t.me/+…");
        assert!(!shown.contains("SecretHash99"));
    }
}

#[test]
fn the_display_form_of_a_username_has_an_at_and_of_a_number_none() {
    assert_eq!(display_reference("https://t.me/Uy_Bancos"), "@uy_bancos");
    assert_eq!(display_reference("-1001234567890"), "-1001234567890");
}

#[test]
fn an_invitation_is_recognised_in_every_form() {
    assert!(is_invitation("https://t.me/+AbC"));
    assert!(is_invitation("t.me/joinchat/AbC"));
    assert!(!is_invitation("@name"));
    assert!(!is_invitation("-100123"));
}

#[test]
fn the_key_is_a_sha256_and_equal_for_equal_chats() {
    let key = ref_key("@Name");
    assert_eq!(key.len(), 64);
    assert!(key.chars().all(|c| c.is_ascii_hexdigit()));
    assert_eq!(key, ref_key("https://t.me/name/"));
    assert_ne!(key, ref_key("@other"));
}

#[test]
fn invitation_hashes_differing_in_case_are_different_chats() {
    assert_ne!(ref_key("https://t.me/+AbC"), ref_key("https://t.me/+abc"));
}

#[test]
fn the_key_does_not_contain_the_hash() {
    assert!(!ref_key("https://t.me/+SecretHash99").contains("SecretHash99"));
}

fn row(title: Option<&str>, username: Option<&str>) -> ChatRow {
    ChatRow {
        chat_id: -1001,
        title: title.map(str::to_string),
        username: username.map(str::to_string),
        kind: None,
        folder: None,
        enabled: true,
        local_only: false,
        lang_hint: None,
        tags: vec![],
        message_count: 0,
        first_at: None,
        last_at: None,
    }
}

#[test]
fn a_chat_is_shown_by_title_then_username_then_id() {
    assert_eq!(row(Some("Bancos"), Some("uy")).display_title(), "Bancos");
    assert_eq!(row(None, Some("uy")).display_title(), "@uy");
    assert_eq!(row(None, None).display_title(), "-1001");
    assert_eq!(row(None, None).first(), None);
}

proptest! {
    #[test]
    fn normalising_is_idempotent_and_never_longer_for_names(name in "[A-Za-z][A-Za-z0-9_]{3,20}") {
        let once = normalize_reference(&format!("@{name}"));
        prop_assert_eq!(normalize_reference(&once), once.clone());
        prop_assert_eq!(once, name.to_ascii_lowercase());
    }

    #[test]
    fn an_invitation_never_survives_display(hash in "[A-Za-z0-9_-]{8,24}") {
        let shown = display_reference(&format!("https://t.me/+{hash}"));
        prop_assert!(!shown.contains(&hash));
    }
}

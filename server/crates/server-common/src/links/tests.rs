use super::*;

#[test]
fn a_public_chat_has_a_link_anyone_can_open() {
    assert_eq!(
        public_message_link(Some("uy_bancos"), 5).as_deref(),
        Some("https://t.me/uy_bancos/5")
    );
    assert_eq!(
        public_message_link(Some("@uy_bancos "), 5).as_deref(),
        Some("https://t.me/uy_bancos/5")
    );
}

#[test]
fn a_chat_without_a_username_has_no_public_link() {
    assert_eq!(public_message_link(None, 5), None);
    assert_eq!(public_message_link(Some(""), 5), None);
    assert_eq!(public_message_link(Some("@"), 5), None);
}

#[test]
fn a_private_channel_link_drops_the_minus_100_prefix() {
    assert_eq!(
        member_message_link(-1001234567890, None, 7),
        "https://t.me/c/1234567890/7"
    );
}

#[test]
fn a_chat_id_without_the_prefix_is_used_as_it_is() {
    assert_eq!(member_message_link(-500, None, 7), "https://t.me/c/500/7");
    assert_eq!(member_message_link(500, None, 7), "https://t.me/c/500/7");
}

#[test]
fn a_member_link_prefers_the_public_one() {
    assert_eq!(
        member_message_link(-1001234567890, Some("chan"), 7),
        "https://t.me/chan/7"
    );
}

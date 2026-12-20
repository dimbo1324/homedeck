use super::*;

fn row() -> MessageRow {
    MessageRow {
        chat_id: -1001234567890,
        msg_id: 55,
        date: server_db::to_db("2026-12-20T10:00:00Z".parse().unwrap()),
        text: Some("hello".to_string()),
        aux_text: None,
        sender_id: Some(9),
        reply_to: None,
        urls: None,
        forwarded: false,
        deleted_at: None,
        edit_date: None,
        title: Some("Bancos".to_string()),
        username: Some("uy_bancos".to_string()),
        media_type: None,
    }
}

#[test]
fn the_kind_is_the_media_type_then_a_link_then_text() {
    let mut message = row();
    assert_eq!(message.kind(), "text");
    message.urls = Some(vec!["https://a.example".to_string()]);
    assert_eq!(message.kind(), "link");
    message.urls = Some(vec![]);
    assert_eq!(message.kind(), "text");
    for (media, kind) in [
        ("voice", "voice"),
        ("video_note", "voice"),
        ("audio", "voice"),
        ("photo", "photo"),
        ("document", "document"),
        ("video", "video"),
    ] {
        message.media_type = Some(media.to_string());
        assert_eq!(message.kind(), kind, "{media}");
    }
    message.urls = Some(vec!["https://a.example".to_string()]);
    message.media_type = Some("photo".to_string());
    assert_eq!(message.kind(), "photo");
}

#[test]
fn a_public_chat_has_a_public_link_and_a_private_one_a_member_link() {
    let (link, public) = row().link();
    assert_eq!(link, "https://t.me/uy_bancos/55");
    assert!(public);
    let mut private = row();
    private.username = None;
    let (link, public) = private.link();
    assert_eq!(link, "https://t.me/c/1234567890/55");
    assert!(!public);
}

#[test]
fn the_body_is_the_text_or_else_the_attachment_text() {
    let mut message = row();
    assert_eq!(message.body(), "hello");
    message.text = Some("  ".to_string());
    message.aux_text = Some("transcript".to_string());
    assert_eq!(message.body(), "transcript");
    message.text = None;
    message.aux_text = None;
    assert_eq!(message.body(), "");
}

#[test]
fn the_chat_is_shown_by_title_then_username_then_id() {
    let mut message = row();
    assert_eq!(message.chat_title(), "Bancos");
    message.title = None;
    assert_eq!(message.chat_title(), "@uy_bancos");
    message.username = None;
    assert_eq!(message.chat_title(), "-1001234567890");
}

#[test]
fn a_title_with_a_secret_is_cleaned() {
    let mut message = row();
    message.title = Some("Chat token = abcdef123456".to_string());
    assert!(!message.chat_title().contains("abcdef123456"));
}

#[test]
fn a_source_carries_what_a_citation_shows_and_a_clipped_snippet() {
    let source = row().source(&"x".repeat(1000));
    assert_eq!((source.chat_id, source.msg_id), (-1001234567890, 55));
    assert_eq!(source.chat_title, "Bancos");
    assert_eq!(source.link.as_deref(), Some("https://t.me/uy_bancos/55"));
    assert_eq!(source.snippet.chars().count(), SNIPPET_CHARS + 1);
    assert_eq!(source.marker(), "[c:-1001234567890:55]");
}

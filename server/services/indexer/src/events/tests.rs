use server_common::events::MediaType;

use super::*;
use crate::rows::{Analysis, LinkRef};

fn date() -> Timestamp {
    Timestamp::from_second(1_767_225_600).unwrap()
}

fn row(text: Option<&str>) -> MessageRow {
    MessageRow {
        chat_id: -1001,
        msg_id: 5,
        date: date(),
        edit_date: None,
        sender_id: Some(7),
        text: text.map(str::to_string),
        reply_to: Some(4),
        topic_id: None,
        grouped_id: None,
        forwarded: true,
        service: None,
        link: None,
        media: None,
        views: None,
        forwards: None,
        reactions: None,
        reactions_total: None,
        hidden_urls: None,
        analysis: Analysis {
            lang: Some("en".into()),
            text_hash: Some(42),
            simhash: None,
        },
        archive_part: "2026-12_001".into(),
        links: vec![
            LinkRef {
                url: "https://e.org".into(),
                hash: "h".into(),
                internal: None
            };
            2
        ],
        media_kind: Some("voice".into()),
    }
}

fn payload(event: &PendingEvent) -> &Value {
    &event.envelope.payload
}

#[test]
fn an_ingested_event_has_a_deterministic_id_and_its_chats_subject() {
    let first = ingested("indexer", &row(Some("hi")));
    let again = ingested("indexer", &row(Some("hi")));
    assert_eq!(first.subject, "msg.ingested.-1001");
    assert_eq!(first.envelope.id, "msg.ingested:-1001:5:0");
    assert_eq!(first.envelope.id, again.envelope.id);
    assert_eq!(first.envelope.kind, "msg.ingested");
    assert_eq!(first.envelope.source, "indexer");
}

#[test]
fn an_ingested_payload_carries_the_keys_and_the_counts() {
    let event = ingested("indexer", &row(Some("hi")));
    let body = payload(&event);
    assert_eq!(body["chat_id"], -1001);
    assert_eq!(body["msg_id"], 5);
    assert_eq!(body["text"], "hi");
    assert_eq!(body["text_truncated"], false);
    assert_eq!(body["lang"], "en");
    assert_eq!(body["text_hash"], 42);
    assert_eq!(body["reply_to"], 4);
    assert_eq!(body["forwarded"], true);
    assert_eq!(body["media_type"], MediaType::Voice.as_str());
    assert_eq!(body["url_count"], 2);
}

#[test]
fn a_long_text_is_clipped_to_four_kilobytes_and_flagged() {
    let long = "я".repeat(5000);
    let event = ingested("indexer", &row(Some(&long)));
    let body = payload(&event);
    assert!(body["text"].as_str().unwrap().len() <= server_common::events::MAX_EVENT_TEXT_BYTES);
    assert_eq!(body["text_truncated"], true);
}

#[test]
fn a_message_without_text_has_a_null_text() {
    let event = ingested("indexer", &row(None));
    assert!(payload(&event)["text"].is_null());
}

#[test]
fn an_edit_event_is_keyed_by_the_edit_moment_so_successive_edits_are_distinct() {
    let edit = |seconds: i64| EditRow {
        chat_id: -1001,
        msg_id: 5,
        edit_date: Timestamp::from_second(seconds).unwrap(),
        text: Some("new".into()),
        analysis: Analysis::default(),
        links: vec![],
    };
    let a = edited("indexer", date(), &edit(100));
    let b = edited("indexer", date(), &edit(200));
    assert_eq!(a.envelope.id, "msg.edited:-1001:5:100");
    assert_ne!(a.envelope.id, b.envelope.id);
    assert_eq!(a.subject, "msg.edited.-1001");
    assert_eq!(payload(&a)["msg_id"], 5);
}

#[test]
fn a_deletion_event_is_keyed_by_its_lowest_id_and_the_moment() {
    let event = deleted("indexer", -1001, vec![9, 3, 7], date());
    assert_eq!(
        event.envelope.id,
        format!("msg.deleted:-1001:3:{}", date().as_second())
    );
    assert_eq!(event.subject, "msg.deleted.-1001");
    assert_eq!(payload(&event)["msg_ids"], serde_json::json!([9, 3, 7]));
}

fn job(kind: MediaType, sha: &str) -> MediaJob {
    MediaJob {
        chat_id: -1001,
        msg_id: 5,
        date: date(),
        media_type: kind,
        file_path: "chat_-1001/media/2026-12/5.ogg".into(),
        sha256: sha.into(),
        mime: Some("audio/ogg".into()),
        size: Some(10),
        duration_s: None,
        grouped_id: None,
        lang_hint: None,
        candidate: false,
    }
}

#[test]
fn a_media_job_goes_to_its_types_subject_with_the_file_in_its_id() {
    let sha = "ab".repeat(32);
    let event = media("indexer", &job(MediaType::Voice, &sha)).unwrap();
    assert_eq!(event.subject, "media.voice");
    assert_eq!(
        event.envelope.id,
        format!("media.voice.{}:-1001:5:0", &sha[..16])
    );
    let other = media("indexer", &job(MediaType::Voice, &"cd".repeat(32))).unwrap();
    assert_ne!(
        event.envelope.id, other.envelope.id,
        "a changed file is a new job"
    );
    for (kind, subject) in [
        (MediaType::VideoNote, "media.video_note"),
        (MediaType::Audio, "media.audio"),
        (MediaType::Photo, "media.photo"),
        (MediaType::Document, "media.document"),
    ] {
        assert_eq!(media("indexer", &job(kind, &sha)).unwrap().subject, subject);
    }
}

#[test]
fn types_nobody_processes_publish_no_media_event() {
    for kind in [MediaType::Video, MediaType::Sticker, MediaType::Other] {
        assert!(media("indexer", &job(kind, "x")).is_none());
    }
}

#[test]
fn a_link_event_is_keyed_by_the_url_hash_and_the_message() {
    let event = link_found("indexer", "https://e.org/a", "abc", -1001, 5, date());
    assert_eq!(event.subject, "link.found");
    assert_eq!(event.envelope.id, "link.found.abc:-1001:5:0");
    assert_eq!(payload(&event)["url_hash"], "abc");
    let other = link_found("indexer", "https://e.org/b", "def", -1001, 5, date());
    assert_ne!(event.envelope.id, other.envelope.id);
}

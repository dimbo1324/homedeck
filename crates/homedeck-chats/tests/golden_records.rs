//! Records against bytes that ChatImport's own `record_to_bytes` wrote
//! (`tests/fixtures/foundation/generate.py`).

use std::fs;
use std::path::PathBuf;

use homedeck_chats::record::read::decode_line;
use homedeck_chats::record::write::json_line_bytes;
use homedeck_chats::{
    DeleteRecord, EditRecord, MediaInfo, MediaSavedRecord, MessageRecord, Record, UtcSeconds,
};

const CHAT: i64 = -1_001_234_567_890;

fn at(text: &str) -> UtcSeconds {
    UtcSeconds::parse(text).expect("a valid test date")
}

fn fixture(name: &str) -> Vec<u8> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/foundation")
        .join(format!("{name}.jsonl"));
    fs::read(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

fn message(text: &str) -> MessageRecord {
    MessageRecord {
        chat_id: CHAT,
        msg_id: 4821,
        date: at("2026-11-30T15:04:05Z"),
        fetched_at: at("2026-11-30T15:04:09Z"),
        text: text.to_string(),
        edit_date: None,
        sender_id: None,
        sender_name: None,
        sender_username: None,
        reply_to_msg_id: None,
        topic_id: None,
        grouped_id: None,
        forwarded: false,
        service: None,
        link: None,
        media: None,
    }
}

fn media_full() -> MediaInfo {
    MediaInfo {
        kind: "document".to_string(),
        mime: Some("application/pdf".to_string()),
        size: Some(123_456),
        duration: Some(7),
        width: Some(640),
        height: Some(480),
        file_name: Some("report \"final\".pdf".to_string()),
        file: Some("media/2026-11/4821.pdf".to_string()),
    }
}

fn message_full() -> MessageRecord {
    MessageRecord {
        text: "Does any bank open an account without residency?".to_string(),
        edit_date: Some(at("2026-11-30T15:10:00Z")),
        sender_id: Some(555_000_111),
        sender_name: Some("Ana G\u{f3}mez".to_string()),
        sender_username: Some("ana_g".to_string()),
        reply_to_msg_id: Some(4810),
        topic_id: Some(12),
        grouped_id: Some(987_654_321_098_765),
        forwarded: true,
        service: Some("pin".to_string()),
        link: Some("https://t.me/c/1234567890/4821".to_string()),
        media: Some(media_full()),
        ..message("")
    }
}

fn big_text() -> String {
    (0..3000)
        .map(|i| {
            format!("line {i}: \u{43f}\u{440}\u{438}\u{432}\u{435}\u{442} \"q\" \\ / \u{1f600}\n")
        })
        .collect()
}

fn edit_full() -> EditRecord {
    EditRecord {
        chat_id: CHAT,
        msg_id: 4821,
        edit_date: at("2026-11-30T15:10:00Z"),
        fetched_at: at("2026-11-30T15:10:02Z"),
        text: "Edited \u{2028} text".to_string(),
        media: Some(media_full()),
        detected_by: "recheck".to_string(),
    }
}

fn cases() -> Vec<(&'static str, Record)> {
    vec![
        ("message_full", Record::Message(message_full())),
        (
            "message_nulls",
            Record::Message(MessageRecord {
                media: Some(MediaInfo {
                    kind: "photo".to_string(),
                    ..MediaInfo::default()
                }),
                ..message("")
            }),
        ),
        (
            "message_unicode",
            Record::Message(message(
                "\u{41f}\u{440}\u{438}\u{432}\u{435}\u{442}, \u{43c}\u{438}\u{440}! \u{bf}C\u{f3}mo est\u{e1}s, se\u{f1}or? \u{1f600}\u{1f468}\u{200d}\u{1f469}\u{200d}\u{1f467} \u{5e9}\u{5dc}\u{5d5}\u{5dd} \u{645}\u{631}\u{62d}\u{628}\u{627} \u{e9}\u{f1}\u{fc} \u{4f60}\u{597d}",
            )),
        ),
        (
            "message_linebreaks",
            Record::Message(message(
                "a\u{2028}b\u{2029}c\u{85}d\u{2028}\u{2029}\u{85} end",
            )),
        ),
        (
            "message_controls",
            Record::Message(message(&format!(
                "{}\u{7f}/\\\"~",
                (0u8..32).map(char::from).collect::<String>()
            ))),
        ),
        ("message_big", Record::Message(message(&big_text()))),
        ("edit_full", Record::Edit(edit_full())),
        (
            "edit_nulls",
            Record::Edit(EditRecord {
                chat_id: 1,
                msg_id: 2,
                edit_date: at("2026-11-30T15:10:00Z"),
                fetched_at: at("2026-11-30T15:04:09Z"),
                text: String::new(),
                media: None,
                detected_by: "event".to_string(),
            }),
        ),
        (
            "delete",
            Record::Delete(DeleteRecord {
                chat_id: CHAT,
                msg_ids: vec![4822, 4823],
                fetched_at: at("2026-12-01T04:00:12Z"),
                detected_by: "recheck".to_string(),
            }),
        ),
        (
            "delete_empty",
            Record::Delete(DeleteRecord {
                chat_id: 5,
                msg_ids: Vec::new(),
                fetched_at: at("2026-11-30T15:04:09Z"),
                detected_by: "event".to_string(),
            }),
        ),
        (
            "media_saved",
            Record::MediaSaved(MediaSavedRecord {
                chat_id: CHAT,
                msg_id: 4821,
                file: "media/2026-11/4821.jpg".to_string(),
                fetched_at: at("2026-11-30T15:04:09Z"),
            }),
        ),
    ]
}

#[test]
fn a_message_record_serializes_byte_for_byte_like_chatimport() {
    for (name, record) in cases() {
        assert_eq!(json_line_bytes(&record), fixture(name), "{name}");
    }
}

#[test]
fn what_chatimport_wrote_decodes_to_the_same_records() {
    for (name, record) in cases() {
        assert_eq!(decode_line(&fixture(name)), Some(record), "{name}");
    }
}

#[test]
fn every_control_character_is_escaped_like_python_json_dumps() {
    for code in 0u8..32 {
        let record = Record::Message(message(&char::from(code).to_string()));
        let line = String::from_utf8(json_line_bytes(&record)).expect("utf-8");
        let expected = match code {
            8 => "\\b".to_string(),
            9 => "\\t".to_string(),
            10 => "\\n".to_string(),
            12 => "\\f".to_string(),
            13 => "\\r".to_string(),
            other => format!("\\u{other:04x}"),
        };
        assert!(
            line.contains(&format!("\"text\":\"{expected}\"")),
            "{code}: {line}"
        );
        assert_eq!(line.matches('\n').count(), 1, "{code}");
    }
}

#[test]
fn line_separators_are_escaped_and_other_non_ascii_is_written_raw() {
    let record = Record::Message(message(
        "\u{2028}\u{2029}\u{85}\u{a0}\u{e9}\u{1f600}\u{7f}/",
    ));
    let line = String::from_utf8(json_line_bytes(&record)).expect("utf-8");
    assert!(line.contains("\"text\":\"\\u2028\\u2029\\u0085\u{a0}\u{e9}\u{1f600}\u{7f}/\""));
    assert!(!line.contains(['\u{2028}', '\u{2029}', '\u{85}']));
}

#[test]
fn keys_are_written_in_the_documented_order_for_every_kind() {
    let expected: [(&str, &[&str]); 4] = [
        (
            "message_full",
            &[
                "v",
                "kind",
                "source",
                "chat_id",
                "msg_id",
                "date",
                "edit_date",
                "fetched_at",
                "sender_id",
                "sender_name",
                "sender_username",
                "text",
                "reply_to_msg_id",
                "topic_id",
                "grouped_id",
                "forwarded",
                "service",
                "link",
                "media",
            ],
        ),
        (
            "edit_full",
            &[
                "v",
                "kind",
                "chat_id",
                "msg_id",
                "edit_date",
                "text",
                "media",
                "detected_by",
                "fetched_at",
            ],
        ),
        (
            "delete",
            &[
                "v",
                "kind",
                "chat_id",
                "msg_ids",
                "detected_by",
                "fetched_at",
            ],
        ),
        (
            "media_saved",
            &["v", "kind", "chat_id", "msg_id", "file", "fetched_at"],
        ),
    ];
    for (name, keys) in expected {
        let record = cases()
            .into_iter()
            .find(|(case, _)| *case == name)
            .expect("a known case")
            .1;
        let line = String::from_utf8(json_line_bytes(&record)).expect("utf-8");
        let mut from = 0;
        for key in keys {
            let found = line[from..]
                .find(&format!("\"{key}\":"))
                .unwrap_or_else(|| panic!("{name}: {key} is missing or out of order"));
            from += found + key.len();
        }
    }
}

#[test]
fn null_is_written_and_raw_is_never_written() {
    let line = String::from_utf8(json_line_bytes(&Record::Message(message("")))).expect("utf-8");
    assert!(line.contains("\"edit_date\":null,"));
    assert!(line.contains("\"sender_name\":null,"));
    assert!(line.ends_with("\"media\":null}\n"));
    assert!(!line.contains("\"raw\""));
}

#[test]
fn a_line_that_is_not_json_decodes_to_none_instead_of_panicking() {
    let junk: [&[u8]; 9] = [
        b"",
        b"   ",
        b"not json",
        b"{\"v\":1,\"kind\":\"message\",\"chat_id\":",
        b"\xff\xfe\x00",
        b"\"just a string\"",
        b"42",
        b"null",
        b"{\"kind\":\"message\"}",
    ];
    for line in junk {
        assert_eq!(decode_line(line), None, "{line:?}");
    }
    let deep = format!("{}{}", "[".repeat(100_000), "]".repeat(100_000));
    assert_eq!(decode_line(deep.as_bytes()), None);
}

#[test]
fn a_json_array_line_decodes_to_none() {
    assert_eq!(decode_line(b"[]"), None);
    assert_eq!(decode_line(b"[{\"kind\":\"delete\"}]"), None);
}

#[test]
fn an_unknown_kind_or_a_missing_required_field_decodes_to_none() {
    assert_eq!(
        decode_line(br#"{"v":1,"kind":"reaction","chat_id":1}"#),
        None
    );
    assert_eq!(decode_line(br#"{"v":1,"kind":7,"chat_id":1}"#), None);
    let no_date = br#"{"v":1,"kind":"media_saved","chat_id":1,"msg_id":2,"file":"x"}"#;
    assert_eq!(decode_line(no_date), None);
    let bad_date = br#"{"kind":"delete","chat_id":1,"msg_ids":[1],"fetched_at":"yesterday"}"#;
    assert_eq!(decode_line(bad_date), None);
    let bad_ids =
        br#"{"kind":"delete","chat_id":1,"msg_ids":"12","fetched_at":"2026-11-30T15:04:09Z"}"#;
    assert_eq!(decode_line(bad_ids), None);
}

#[test]
fn missing_optional_fields_default_and_wrong_optional_values_are_dropped() {
    let line = br#"{"kind":"message","chat_id":"-100","msg_id":5.0,"date":"2026-11-30T15:04:05+00:00","fetched_at":"2026-11-30T15:04:09.9Z","text":7,"sender_name":42,"sender_id":"x","forwarded":1,"future_field":{"a":1},"raw":{"b":[1]}}"#;
    let Some(Record::Message(record)) = decode_line(line) else {
        panic!("a tolerant decode keeps this line");
    };
    assert_eq!(record.chat_id, -100);
    assert_eq!(record.msg_id, 5);
    assert_eq!(record.text, "");
    assert_eq!(record.sender_name, None);
    assert_eq!(record.sender_id, None);
    assert!(record.forwarded);
    assert_eq!(record.edit_date, None);
    assert_eq!(record.media, None);
    assert_eq!(record.fetched_at, at("2026-11-30T15:04:09Z"));
}

#[test]
fn an_empty_media_object_is_no_media_and_a_typeless_one_breaks_the_line() {
    let base = |media: &str| {
        format!(
            r#"{{"kind":"edit","chat_id":1,"msg_id":2,"edit_date":"2026-11-30T15:10:00Z","fetched_at":"2026-11-30T15:10:00Z","media":{media}}}"#
        )
    };
    let Some(Record::Edit(edit)) = decode_line(base("{}").as_bytes()) else {
        panic!("an empty media object is no media");
    };
    assert_eq!(edit.media, None);
    assert_eq!(edit.detected_by, "event");
    assert_eq!(decode_line(base(r#"{"mime":"x"}"#).as_bytes()), None);
    assert_eq!(decode_line(base(r#""photo""#).as_bytes()), None);
}

#[test]
fn the_record_month_follows_the_event_date_rule() {
    let late = at("2026-11-30T23:59:59Z");
    let early = at("2026-12-01T00:00:00Z");
    let mut note = message("");
    note.date = late;
    note.fetched_at = early;
    assert_eq!(Record::Message(note).event_date().month_key(), "2026-11");

    let mut edit = edit_full();
    edit.edit_date = early;
    edit.fetched_at = late;
    assert_eq!(Record::Edit(edit).event_date().month_key(), "2026-12");

    let delete = Record::Delete(DeleteRecord {
        chat_id: 1,
        msg_ids: vec![3, 9, 4],
        fetched_at: early,
        detected_by: "event".to_string(),
    });
    assert_eq!(delete.event_date().month_key(), "2026-12");
    assert_eq!(delete.sort_id(), 9);
}

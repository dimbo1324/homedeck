use serde_json::json;

use super::*;

fn message(extra: &str) -> String {
    format!(
        r#"{{"v":1,"kind":"message","source":"telegram","chat_id":-1001,"msg_id":5,"date":"2026-11-30T15:04:05Z","edit_date":null,"fetched_at":"2026-11-30T15:04:09Z","sender_id":7,"sender_name":null,"sender_username":null,"text":"hello","reply_to_msg_id":null,"topic_id":null,"grouped_id":null,"forwarded":false,"service":null,"link":null,"media":null{extra}}}"#
    )
}

#[test]
fn a_message_line_is_a_message_record() {
    let parsed = parse_line(message("").as_bytes()).unwrap();
    let Record::Message(record) = parsed.record else {
        panic!("not a message");
    };
    assert_eq!(
        (record.chat_id, record.msg_id, record.text.as_str()),
        (-1001, 5, "hello")
    );
    assert!(parsed.extras.views.is_none() && parsed.extras.urls.is_empty());
}

#[test]
fn the_other_kinds_parse_and_carry_no_extras() {
    let edit = br#"{"v":1,"kind":"edit","chat_id":-1001,"msg_id":5,"edit_date":"2026-12-01T00:00:00Z","text":"new","media":null,"detected_by":"event","fetched_at":"2026-12-01T00:00:01Z","views":9}"#;
    let delete = br#"{"v":1,"kind":"delete","chat_id":-1001,"msg_ids":[5,6],"detected_by":"recheck","fetched_at":"2026-12-01T04:00:12Z"}"#;
    let saved = br#"{"v":1,"kind":"media_saved","chat_id":-1001,"msg_id":5,"file":"media/2026-11/5.ogg","fetched_at":"2026-12-01T00:00:02Z"}"#;
    assert!(matches!(parse_line(edit).unwrap().record, Record::Edit(_)));
    assert!(parse_line(edit).unwrap().extras.views.is_none());
    assert!(matches!(parse_line(delete).unwrap().record, Record::Delete(d) if d.msg_ids == [5, 6]));
    assert!(
        matches!(parse_line(saved).unwrap().record, Record::MediaSaved(s) if s.file == "media/2026-11/5.ogg")
    );
}

#[test]
fn unknown_kinds_garbled_and_blank_lines_are_skipped_never_fatal() {
    for line in [
        &br#"{"v":9,"kind":"poll","chat_id":1}"#[..],
        b"{\"kind\":\"message\"",
        b"not json at all",
        b"[1,2,3]",
        b"{\"kind\":\"message\",\"chat_id\":\"x\"}",
        b"\xff\xfe",
        b"   ",
        b"",
    ] {
        assert!(
            parse_line(line).is_none(),
            "{:?}",
            String::from_utf8_lossy(line)
        );
    }
}

#[test]
fn white_space_around_a_line_is_ignored() {
    let padded = format!("  \t{}\r", message(""));
    assert!(parse_line(padded.as_bytes()).is_some());
}

#[test]
fn the_stage_four_fields_are_read_when_present() {
    let extra = r#","views":1500,"forwards":12,"reactions":{"total":30,"top":[["👍",20],["🔥",10]]},"urls":["https://example.org/a"," ","https://example.org/b"]"#;
    let extras = parse_line(message(extra).as_bytes()).unwrap().extras;
    assert_eq!(
        (extras.views, extras.forwards, extras.reactions_total),
        (Some(1500), Some(12), Some(30))
    );
    assert_eq!(
        extras.urls,
        ["https://example.org/a", "https://example.org/b"]
    );
    assert_eq!(extras.reactions.unwrap()["top"][0][1], 20);
}

#[test]
fn a_reactions_total_is_summed_from_the_top_when_missing() {
    let extras = parse_line(message(r#","reactions":{"top":[["a",3],["b",4]]}"#).as_bytes())
        .unwrap()
        .extras;
    assert_eq!(extras.reactions_total, Some(7));
}

#[test]
fn fields_of_the_wrong_type_are_ignored() {
    let extra = r#","views":"many","forwards":99999999999,"reactions":[1],"urls":"x""#;
    let extras = parse_line(message(extra).as_bytes()).unwrap().extras;
    assert!(extras.views.is_none() && extras.forwards.is_none());
    assert!(extras.reactions.is_none() && extras.reactions_total.is_none());
    assert!(extras.urls.is_empty());
}

#[test]
fn hidden_urls_are_capped() {
    let urls: Vec<String> = (0..300).map(|i| format!("https://e.org/{i}")).collect();
    let extra = format!(r#","urls":{}"#, serde_json::to_string(&urls).unwrap());
    assert_eq!(
        parse_line(message(&extra).as_bytes())
            .unwrap()
            .extras
            .urls
            .len(),
        MAX_HIDDEN_URLS
    );
}

#[test]
fn nul_characters_are_removed_everywhere_postgres_would_refuse_them() {
    assert_eq!(clean("a\0b"), "ab");
    assert_eq!(clean("plain"), "plain");
    let mut value = json!({"a": ["x\u{0}y", {"b": "z\u{0}"}], "n": 1});
    clean_value(&mut value);
    assert_eq!(value, json!({"a": ["xy", {"b": "z"}], "n": 1}));
    let extras = parse_line(message(r#","urls":["https://e.org/\u0000a"]"#).as_bytes())
        .unwrap()
        .extras;
    assert_eq!(extras.urls, ["https://e.org/a"]);
}

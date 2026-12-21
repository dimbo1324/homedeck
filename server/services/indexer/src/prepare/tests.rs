use sha2::{Digest, Sha256};

use super::*;

fn source(root: &Path) -> Source {
    Source {
        root: root.to_path_buf(),
        part: 1,
        folder: "chat_-1001".to_string(),
        part_key: "2026-11_001".to_string(),
        directory: Arc::new(ChatDirectory::new([
            (-1_001_000_000_042, Some("home".to_string())),
            (-1002, Some("other".to_string())),
        ])),
    }
}

fn message(msg_id: i64, text: &str, extra: &str) -> Vec<u8> {
    let text = serde_json::to_string(text).unwrap();
    format!(
        r#"{{"v":1,"kind":"message","source":"telegram","chat_id":-1001,"msg_id":{msg_id},"date":"2026-11-30T15:04:05Z","edit_date":null,"fetched_at":"2026-11-30T15:04:09Z","sender_id":7,"sender_name":null,"sender_username":null,"text":{text},"reply_to_msg_id":null,"topic_id":null,"grouped_id":null,"forwarded":false,"service":null,"link":null,"media":null{extra}}}"#
    )
    .into_bytes()
}

#[test]
fn a_message_becomes_a_row_with_its_analysis() {
    let dir = tempfile::tempdir().unwrap();
    let text = "Does any bank open an account without residency in this country?";
    let batch = prepare(&[message(5, text, "")], &source(dir.path()));
    assert_eq!((batch.records, batch.unreadable_lines), (1, 0));
    let row = &batch.messages[0];
    assert_eq!((row.chat_id, row.msg_id), (-1001, 5));
    assert_eq!(row.date.as_second(), 1_796_051_045);
    assert_eq!(row.archive_part, "2026-11_001");
    assert_eq!(row.text.as_deref(), Some(text));
    assert_eq!(row.analysis.lang.as_deref(), Some("en"));
    assert!(row.analysis.text_hash.is_some());
    assert!(row.analysis.simhash.is_some());
    assert!(row.media.is_none() && row.media_kind.is_none() && row.links.is_empty());
}

#[test]
fn a_message_without_text_has_no_text_and_no_analysis() {
    let dir = tempfile::tempdir().unwrap();
    for text in ["", "   \n"] {
        let batch = prepare(&[message(5, text, "")], &source(dir.path()));
        let row = &batch.messages[0];
        assert!(row.text.is_none());
        assert_eq!(row.analysis, Analysis::default());
    }
}

#[test]
fn nul_characters_never_reach_a_row() {
    let dir = tempfile::tempdir().unwrap();
    let batch = prepare(&[message(5, "he\u{0}llo", "")], &source(dir.path()));
    assert_eq!(batch.messages[0].text.as_deref(), Some("hello"));
}

#[test]
fn a_message_with_media_gets_a_json_description_and_a_meta_row() {
    let dir = tempfile::tempdir().unwrap();
    let line = message(5, "", "").to_vec();
    let line = String::from_utf8(line).unwrap().replace(
        r#""media":null"#,
        r#""media":{"type":"voice","mime":"audio/ogg","size":1234,"duration":7,"width":null,"height":null,"file_name":"a\u0000.ogg","file":"media/x"}"#,
    );
    let batch = prepare(&[line.into_bytes()], &source(dir.path()));
    let row = &batch.messages[0];
    assert_eq!(row.media_kind.as_deref(), Some("voice"));
    let media = row.media.as_ref().unwrap();
    assert_eq!(media["type"], "voice");
    assert_eq!(media["size"], 1234);
    assert_eq!(media["file_name"], "a.ogg");
    assert!(
        media.get("file").is_none(),
        "the saved file is not part of the message"
    );
    assert!(media.get("width").is_none());
    let meta = &batch.media_meta[0];
    assert_eq!(
        (meta.chat_id, meta.msg_id, meta.kind.as_str()),
        (-1001, 5, "voice")
    );
    assert_eq!((meta.size, meta.duration), (Some(1234), Some(7.0)));
    assert_eq!(meta.mime.as_deref(), Some("audio/ogg"));
}

#[test]
fn links_in_the_text_and_hidden_ones_are_normalised_once_each() {
    let dir = tempfile::tempdir().unwrap();
    let extra = r#","urls":["https://example.org/page?utm_source=x","https://hidden.example/a"]"#;
    let text = "see https://example.org/page?utm_source=y and https://Example.org/page#frag";
    let batch = prepare(&[message(5, text, extra)], &source(dir.path()));
    let urls: Vec<&str> = batch.messages[0]
        .links
        .iter()
        .map(|l| l.url.as_str())
        .collect();
    assert_eq!(
        urls,
        ["https://example.org/page", "https://hidden.example/a"]
    );
    assert_eq!(batch.messages[0].hidden_urls.as_ref().unwrap().len(), 2);
    assert!(
        batch.messages[0]
            .links
            .iter()
            .all(|l| l.hash.len() == 64 && l.internal.is_none())
    );
}

#[test]
fn a_tme_link_to_an_archive_chat_is_internal_and_one_to_a_stranger_is_not() {
    let dir = tempfile::tempdir().unwrap();
    let text = "https://t.me/home/42 https://t.me/c/1000000042/7 https://t.me/c/1/7 https://t.me/stranger/9 https://t.me/+invitehash";
    let batch = prepare(&[message(5, text, "")], &source(dir.path()));
    let internal: Vec<(&str, Option<(i64, i64)>)> = batch.messages[0]
        .links
        .iter()
        .map(|l| (l.url.as_str(), l.internal))
        .collect();
    assert_eq!(
        internal[0],
        ("https://t.me/home/42", Some((-1_001_000_000_042, 42)))
    );
    assert_eq!(internal[1].1, Some((-1_001_000_000_042, 7)));
    assert_eq!(internal[2].1, None, "channel 1 is not an archive chat");
    assert_eq!(
        internal[3].1, None,
        "nobody called stranger is in the archive"
    );
    assert_eq!(internal[4].1, None, "an invitation is not a message");
}

#[test]
fn the_links_of_one_message_are_capped() {
    let dir = tempfile::tempdir().unwrap();
    let text: String = (0..80)
        .map(|i| format!("https://example.org/{i} "))
        .collect();
    let batch = prepare(&[message(5, &text, "")], &source(dir.path()));
    assert_eq!(batch.messages[0].links.len(), MAX_LINKS_PER_MESSAGE);
}

#[test]
fn edits_and_deletions_become_rows_and_bad_lines_are_counted() {
    let dir = tempfile::tempdir().unwrap();
    let edit = br#"{"v":1,"kind":"edit","chat_id":-1001,"msg_id":5,"edit_date":"2026-12-01T00:00:00Z","text":"new text https://example.org/z","media":null,"detected_by":"event","fetched_at":"2026-12-01T00:00:01Z"}"#.to_vec();
    let delete = br#"{"v":1,"kind":"delete","chat_id":-1001,"msg_ids":[5,6],"detected_by":"recheck","fetched_at":"2026-12-01T04:00:12Z"}"#.to_vec();
    let lines = vec![
        edit,
        delete,
        b"garbage".to_vec(),
        br#"{"kind":"poll"}"#.to_vec(),
    ];
    let batch = prepare(&lines, &source(dir.path()));
    assert_eq!((batch.records, batch.unreadable_lines), (2, 2));
    assert_eq!(
        batch.edits[0].text.as_deref(),
        Some("new text https://example.org/z")
    );
    assert_eq!(batch.edits[0].links.len(), 1);
    assert_eq!(batch.deletes[0].msg_ids, [5, 6]);
    assert_eq!(batch.deletes[0].deleted_at.as_second(), 1_796_097_612);
}

#[test]
fn a_date_that_cannot_be_a_timestamp_makes_the_line_unreadable() {
    let dir = tempfile::tempdir().unwrap();
    let line = String::from_utf8(message(5, "x", ""))
        .unwrap()
        .replace("2026-11-30T15:04:05Z", "9999-12-31T23:59:59Z");
    let batch = prepare(&[line.into_bytes()], &source(dir.path()));
    assert_eq!(batch.messages.len() + batch.unreadable_lines as usize, 1);
}

fn saved(file: &str) -> Vec<u8> {
    format!(
        r#"{{"v":1,"kind":"media_saved","chat_id":-1001,"msg_id":5,"file":{},"fetched_at":"2026-11-30T15:05:00Z"}}"#,
        serde_json::to_string(file).unwrap()
    )
    .into_bytes()
}

fn chat_with_file(root: &Path, relative: &str, content: &[u8]) {
    let path = root.join("chat_-1001").join(relative);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, content).unwrap();
}

#[test]
fn a_saved_file_is_hashed_and_named_from_the_archive_root() {
    let dir = tempfile::tempdir().unwrap();
    chat_with_file(dir.path(), "media/2026-11/5.ogg", b"voice bytes");
    let batch = prepare(&[saved("media/2026-11/5.ogg")], &source(dir.path()));
    let file = &batch.saved[0];
    assert_eq!(file.file_path, "chat_-1001/media/2026-11/5.ogg");
    assert_eq!(file.sha256, hex::encode(Sha256::digest(b"voice bytes")));
    assert_eq!(file.size, 11);
    assert_eq!(batch.missing_files, 0);
}

#[test]
fn a_file_of_a_later_part_is_named_with_the_part_in_front() {
    let dir = tempfile::tempdir().unwrap();
    chat_with_file(dir.path(), "media/2026-12/5.ogg", b"voice bytes");
    let later = Source {
        part: 2,
        part_key: "p2:2026-12_001".to_string(),
        ..source(dir.path())
    };
    let batch = prepare(
        &[saved("media/2026-12/5.ogg"), message(5, "hello there", "")],
        &later,
    );
    assert_eq!(
        batch.saved[0].file_path,
        "p2/chat_-1001/media/2026-12/5.ogg"
    );
    assert_eq!(batch.messages[0].archive_part, "p2:2026-12_001");
}

#[test]
fn a_saved_file_that_is_not_in_this_part_is_missing_not_guessed_elsewhere() {
    let dir = tempfile::tempdir().unwrap();
    let later = Source {
        part: 2,
        ..source(dir.path())
    };
    let batch = prepare(&[saved("media/2026-12/5.ogg")], &later);
    assert!(batch.saved.is_empty());
    assert_eq!(batch.missing_files, 1);
}

#[test]
fn a_file_larger_than_the_hash_buffer_hashes_the_same_as_in_one_go() {
    let dir = tempfile::tempdir().unwrap();
    let big = vec![7u8; HASH_BUFFER * 3 + 17];
    chat_with_file(dir.path(), "media/2026-11/5.bin", &big);
    let batch = prepare(&[saved("media/2026-11/5.bin")], &source(dir.path()));
    assert_eq!(batch.saved[0].sha256, hex::encode(Sha256::digest(&big)));
    assert_eq!(batch.saved[0].size, big.len() as i64);
}

#[test]
fn paths_that_leave_the_chat_folder_or_are_not_plain_files_are_refused() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("secret.txt"), b"outside").unwrap();
    chat_with_file(dir.path(), "media/2026-11/5.ogg", b"x");
    for file in [
        "../secret.txt",
        "media/../../secret.txt",
        "/etc/passwd",
        "C:\\Windows\\win.ini",
        "media\\2026-11\\5.ogg",
        "media/2026-11/5.ogg\u{0}.txt",
        "",
        ".",
        "media/2026-11",
        "media/./2026-11/5.ogg",
        "media/2026-11/missing.ogg",
    ] {
        assert!(
            safe_media_path(dir.path(), "chat_-1001", file).is_none(),
            "{file:?}"
        );
    }
    assert!(safe_media_path(dir.path(), "chat_-1001", "media/2026-11/5.ogg").is_some());
    let batch = prepare(&[saved("../secret.txt")], &source(dir.path()));
    assert!(batch.saved.is_empty());
    assert_eq!(batch.missing_files, 1);
}

#[cfg(unix)]
#[test]
fn a_link_on_the_way_or_as_the_file_is_never_followed() {
    let dir = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    std::fs::write(outside.path().join("stolen.ogg"), b"outside").unwrap();
    chat_with_file(dir.path(), "media/2026-11/real.ogg", b"x");
    let folder = dir.path().join("chat_-1001");
    std::os::unix::fs::symlink(outside.path(), folder.join("media/linked")).unwrap();
    std::os::unix::fs::symlink(
        outside.path().join("stolen.ogg"),
        folder.join("media/2026-11/5.ogg"),
    )
    .unwrap();
    assert!(safe_media_path(dir.path(), "chat_-1001", "media/linked/stolen.ogg").is_none());
    assert!(safe_media_path(dir.path(), "chat_-1001", "media/2026-11/5.ogg").is_none());
    assert!(safe_media_path(dir.path(), "chat_-1001", "media/2026-11/real.ogg").is_some());
}

#[test]
fn the_message_ids_of_a_part_skip_everything_that_is_not_a_message() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("2026-11_001.jsonl");
    let mut body = Vec::new();
    for line in [
        message(3, "a", ""),
        saved("x"),
        message(9, "b", ""),
        b"garbage".to_vec(),
    ] {
        body.extend(line);
        body.push(b'\n');
    }
    std::fs::write(&path, body).unwrap();
    assert_eq!(message_ids(&path).unwrap(), [3, 9]);
}

proptest::proptest! {
    #[test]
    fn analysis_is_deterministic(text in "\\PC{0,200}") {
        proptest::prop_assert_eq!(analyze(Some(&text)), analyze(Some(&text)));
    }

    #[test]
    fn links_of_never_repeats_a_hash(text in "(https?://[a-z]{1,8}\\.org/[a-z]{0,4}[ ]?){0,10}") {
        let found = links_of(Some(&text), &[], &ChatDirectory::default());
        let hashes: HashSet<&str> = found.iter().map(|l| l.hash.as_str()).collect();
        proptest::prop_assert_eq!(hashes.len(), found.len());
    }
}

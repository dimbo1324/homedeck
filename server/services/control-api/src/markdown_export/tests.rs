use pretty_assertions::assert_eq;

use super::entries::{Entry, report_text};
use super::front::{self, Front};
use super::sources::{self, ChatInfo};
use super::write_all;

fn chat(chat_id: i64, title: &str, username: Option<&str>, local_only: bool) -> ChatInfo {
    ChatInfo {
        chat_id,
        title: Some(title.to_string()),
        username: username.map(str::to_string),
        local_only,
    }
}

#[test]
fn a_quoted_value_survives_quotes_backslashes_and_line_breaks() {
    assert_eq!(front::quote("plain"), "\"plain\"");
    assert_eq!(front::quote("a \"b\" \\ c"), "\"a \\\"b\\\" \\\\ c\"");
    assert_eq!(front::quote("one\ntwo\tthree"), "\"one\\ntwo\\tthree\"");
    assert_eq!(front::quote("bell\u{7}"), "\"bell\\u0007\"");
    assert_eq!(front::quote("Чат: «да»"), "\"Чат: «да»\"");
}

#[test]
fn the_front_matter_lists_the_sources_and_marks_a_private_note() {
    let names = vec!["Чат \"один\"".to_string(), "Two".to_string()];
    let front = Front {
        kind: "digest",
        id: 7,
        date: "2026-12-21T08:00:00+03:00",
        sources: &names,
        model: Some("m"),
        rating: Some("up"),
        private: true,
    };
    assert_eq!(
        front::render(&front, "# Title\n\nbody\n\n"),
        "---\ntype: \"digest\"\nid: 7\ndate: \"2026-12-21T08:00:00+03:00\"\nsources:\n  - \"Чат \\\"один\\\"\"\n  - \"Two\"\nmodel: \"m\"\nrating: \"up\"\nprivate: true\n---\n\n# Title\n\nbody\n"
    );
}

#[test]
fn a_note_without_sources_model_or_rating_says_so_and_is_not_private() {
    let front = Front {
        kind: "report-morning",
        id: 1,
        date: "d",
        sources: &[],
        model: None,
        rating: None,
        private: false,
    };
    assert_eq!(
        front::render(&front, "x"),
        "---\ntype: \"report-morning\"\nid: 1\ndate: \"d\"\nsources: []\n---\n\nx\n"
    );
}

#[test]
fn a_file_name_is_the_date_and_the_id_and_safe_on_windows() {
    assert_eq!(front::file_name("2026-12-21", None, 42), "2026-12-21_42.md");
    assert_eq!(
        front::file_name("2026-12-21", Some("morning"), 3),
        "2026-12-21_morning_3.md"
    );
    assert_eq!(
        front::file_name("2026/12:21", Some("a?b*c"), 3),
        "2026_12_21_a_b_c_3.md"
    );
    assert_eq!(front::safe_part(""), "_");
}

#[test]
fn a_link_in_the_sources_list_keeps_its_target_whole() {
    assert_eq!(front::link_text("A [b] c"), "A \\[b\\] c");
    assert_eq!(
        front::link_target("https://t.me/x/1 (2)"),
        "https://t.me/x/1%20(2%29"
    );
}

#[test]
fn links_name_their_chats_and_a_local_only_chat_makes_the_note_private() {
    let chats = vec![
        chat(1, "Open", Some("open_chat"), false),
        chat(-1001234, "Hidden", None, true),
    ];
    let public = sources::of_links(["https://t.me/Open_Chat/5"], &chats);
    assert_eq!(public.names, ["Open"]);
    assert!(!public.private);
    let private = sources::of_links(
        [
            "https://t.me/open_chat/5",
            "https://t.me/c/1234/9",
            "https://example.org/x",
        ],
        &chats,
    );
    assert_eq!(private.names, ["Hidden", "Open"]);
    assert!(private.private);
    assert_eq!(
        sources::of_links(["https://example.org/x"], &chats),
        sources::Sources::default()
    );
}

#[test]
fn chat_ids_name_their_chats() {
    let chats = vec![chat(1, "Open", None, false), chat(2, "Hidden", None, true)];
    let found = sources::of_chat_ids([2, 2, 99], &chats);
    assert_eq!(found.names, ["Hidden"]);
    assert!(found.private);
}

fn entry(name: &str, content: &str) -> Entry {
    Entry {
        folder: "digests",
        name: name.to_string(),
        content: content.to_string(),
    }
}

#[tokio::test]
async fn a_second_run_changes_nothing_and_a_changed_note_is_rewritten_in_place() {
    let root = tempfile::tempdir().expect("a folder");
    let first = write_all(
        root.path(),
        &[],
        vec![
            entry("2026-12-21_1.md", "one"),
            entry("2026-12-21_2.md", "two"),
        ],
    )
    .await;
    assert_eq!((first.written, first.unchanged, first.failed), (2, 0, 0));
    let second = write_all(
        root.path(),
        &[],
        vec![
            entry("2026-12-21_1.md", "one"),
            entry("2026-12-21_2.md", "two"),
        ],
    )
    .await;
    assert_eq!((second.written, second.unchanged, second.failed), (0, 2, 0));
    let third = write_all(
        root.path(),
        &[],
        vec![entry("2026-12-21_1.md", "one, edited")],
    )
    .await;
    assert_eq!((third.written, third.unchanged, third.failed), (1, 0, 0));
    let folder = root.path().join("digests");
    let mut names: Vec<String> = std::fs::read_dir(&folder)
        .expect("a listing")
        .map(|item| {
            item.expect("an entry")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    names.sort();
    assert_eq!(names, ["2026-12-21_1.md", "2026-12-21_2.md"]);
    assert_eq!(
        std::fs::read_to_string(folder.join("2026-12-21_1.md")).expect("a note"),
        "one, edited"
    );
}

#[tokio::test]
async fn a_note_that_cannot_be_written_is_counted_and_the_others_still_are() {
    let root = tempfile::tempdir().expect("a folder");
    std::fs::write(
        root.path().join("digests"),
        b"a file where a folder belongs",
    )
    .expect("a file");
    let result = write_all(
        root.path(),
        &[],
        vec![
            entry("a.md", "x"),
            Entry {
                folder: "answers",
                name: "b.md".to_string(),
                content: "y".to_string(),
            },
        ],
    )
    .await;
    assert_eq!((result.written, result.unchanged, result.failed), (1, 0, 1));
}

#[tokio::test]
async fn a_note_an_older_part_already_holds_is_not_written_again() {
    let old = tempfile::tempdir().expect("a folder");
    let active = tempfile::tempdir().expect("a folder");
    write_all(old.path(), &[], vec![entry("2026-12-21_1.md", "one")]).await;
    let read = [old.path().to_path_buf(), active.path().to_path_buf()];
    let same = write_all(active.path(), &read, vec![entry("2026-12-21_1.md", "one")]).await;
    assert_eq!((same.written, same.unchanged, same.failed), (0, 1, 0));
    assert!(!active.path().join("digests").exists());
    let edited = write_all(active.path(), &read, vec![entry("2026-12-21_1.md", "two")]).await;
    assert_eq!((edited.written, edited.unchanged, edited.failed), (1, 0, 0));
}

#[test]
fn a_digest_made_from_a_private_chat_is_private_though_it_links_to_nothing() {
    let chats = [
        chat(1, "Open", Some("open_chat"), false),
        chat(2, "Hidden", None, true),
    ];
    let made_from = |ids: serde_json::Value, removed: bool| {
        serde_json::json!([
            { "no": 1, "links": ["https://t.me/open_chat/5"], "chat_ids": [1] },
            { "no": 2, "links": [], "chat_ids": ids, "removed": removed },
        ])
    };
    let private = sources::of_digest_items(&made_from(serde_json::json!([2]), false), &chats);
    assert_eq!(private.names, ["Hidden", "Open"]);
    assert!(private.private);
    let removed = sources::of_digest_items(&made_from(serde_json::json!([2]), true), &chats);
    assert_eq!(removed.names, ["Open"]);
    assert!(!removed.private);
    let unknown = sources::of_digest_items(&made_from(serde_json::json!([77]), false), &chats);
    assert!(unknown.private);
}

#[test]
fn a_kept_report_becomes_markdown_and_one_that_cannot_be_read_stays_json() {
    let empty = serde_json::json!({ "most": [], "never": [], "idle": [] });
    let weekly = serde_json::json!({
        "at": "2026-12-21T06:00:00Z", "week_from": "2026-12-14T06:00:00Z",
        "week_to": "2026-12-21T06:00:00Z", "history_days": 12, "enough_history": true,
        "slowest": [], "slower": [], "failures": [], "new_failures": [],
        "tools": { "most": [{ "name": "search_messages", "count": 12 }], "never": [], "idle": [] },
        "commands": empty, "presets": empty,
        "models": [], "growth": [], "disk_forecasts": [], "observations": []
    });
    let utc = jiff::tz::TimeZone::UTC;
    assert_eq!(
        report_text("weekly", &weekly, &utc),
        "# Weekly report, 2026-12-14 06:00:00 +00:00 to 2026-12-21 06:00:00 +00:00 (12 days of history)\n\n## Tools\n\n- search_messages: 12"
    );
    let strange = report_text("morning", &serde_json::json!({ "old": 1 }), &utc);
    assert!(strange.contains("```json") && strange.contains("\"old\": 1"));
}

//! `homedeck knowledge` over an invented archive.

use std::path::PathBuf;

use crate::{Sandbox, json, stderr, stdout};

pub(crate) fn archive(sandbox: &Sandbox) -> PathBuf {
    let root = sandbox.out.path().join("archive");
    let folder = root.join("banks_-1001000000001");
    std::fs::create_dir_all(&folder).unwrap();
    let line = |id: i64, day: &str, text: &str| {
        format!(
            "{{\"v\":1,\"kind\":\"message\",\"source\":\"telegram\",\"chat_id\":-1001000000001,\
             \"msg_id\":{id},\"date\":\"{day}T12:00:00Z\",\"edit_date\":null,\
             \"fetched_at\":\"{day}T12:00:01Z\",\"sender_id\":5,\"sender_name\":\"Ana Example\",\
             \"sender_username\":null,\"text\":\"{text}\",\"reply_to_msg_id\":null,\
             \"topic_id\":null,\"grouped_id\":null,\"forwarded\":false,\"service\":null,\
             \"link\":null,\"media\":null}}\n"
        )
    };
    let text = line(1, "2026-11-01", "Which bank is open?")
        + &line(2, "2026-11-02", "The bank \\u001b[31mon the corner")
        + &line(3, "2026-11-03", "Good wine");
    std::fs::write(folder.join("2026-11_001.jsonl"), text).unwrap();
    std::fs::write(
        folder.join("state.json"),
        r#"{"v":1,"chat_id":-1001000000001,"title":"Banks","username":"banks_uy","phase":"live","last_id":3,"floor_id":0,"floor_reason":null,"last_recheck_at":null,"newest_date":null,"backfill":{"done":true,"head_id":3,"oldest_done_id":1,"started_at":null},"chunks":{},"updated_at":"2026-11-03T12:00:00Z"}"#,
    )
    .unwrap();
    root
}

#[test]
fn a_search_builds_the_index_and_answers_in_json() {
    let sandbox = Sandbox::new();
    let root = archive(&sandbox).display().to_string();
    let output = sandbox.run(&[
        "knowledge",
        "search",
        "bank",
        "--period",
        "2026-11",
        "--chat",
        "@banks_uy",
        "--zone",
        "UTC",
        "--archive",
        &root,
        "--json",
    ]);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    let payload = json(&output);
    assert_eq!(payload["command"], "knowledge_search");
    assert_eq!(payload["total"], 2);
    assert_eq!(payload["hits"][0]["msg_id"], 2);
    assert_eq!(payload["hits"][0]["date"], "2026-11-02T12:00:00Z");
    assert_eq!(payload["hits"][0]["link"], "https://t.me/banks_uy/2");
    assert_eq!(
        payload["periods"][0],
        "2026-11-01 00:00:00 \u{2013} 2026-12-01 00:00:00 (UTC+00:00)"
    );
    assert!(!stdout(&output).contains("Ana"), "no sender names");
}

#[test]
fn the_human_output_is_one_line_per_message_without_escape_sequences() {
    let sandbox = Sandbox::new();
    let root = archive(&sandbox).display().to_string();
    let output = sandbox.run(&["knowledge", "search", "bank -open", "--archive", &root]);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    let text = stdout(&output);
    assert!(text.contains("2026-11-02T12:00:00Z  Banks  #2"), "{text}");
    assert!(text.contains("Shown 1 of 1."), "{text}");
    assert!(!text.contains('\u{1b}'));
}

#[test]
fn a_message_is_shown_with_its_neighbours_after_a_reindex() {
    let sandbox = Sandbox::new();
    let root = archive(&sandbox).display().to_string();
    let output = sandbox.run(&["knowledge", "reindex", "--archive", &root, "--json"]);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert_eq!(json(&output)["messages"], 3);
    let output = sandbox.run(&[
        "knowledge",
        "context",
        "-1001000000001",
        "2",
        "--before",
        "1",
        "--after",
        "0",
        "--archive",
        &root,
        "--json",
    ]);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    let messages = json(&output)["messages"].clone();
    assert_eq!(messages.as_array().unwrap().len(), 2);
    assert_eq!(messages[1]["is_target"], true);
}

#[test]
fn a_mistake_in_the_query_is_explained_and_fails() {
    let sandbox = Sandbox::new();
    let root = archive(&sandbox).display().to_string();
    let output = sandbox.run(&["knowledge", "search", "a \"bank", "--archive", &root]);
    assert_eq!(output.status.code(), Some(1));
    assert!(stderr(&output).contains("the closing quote is missing (character 3)"));
    let output = sandbox.run(&["knowledge", "search", "bank"]);
    assert_eq!(output.status.code(), Some(1));
    assert!(stderr(&output).contains("--archive"), "{}", stderr(&output));
}

//! `homedeck telegram`'s offline commands over an invented archive: nothing here connects.

use crate::knowledge::archive;
use crate::{Sandbox, json, stderr, stdout};

#[test]
fn a_trim_without_yes_only_shows_what_would_go() {
    let sandbox = Sandbox::new();
    let root = archive(&sandbox);
    let before = std::fs::read(root.join("banks_-1001000000001/2026-11_001.jsonl")).unwrap();
    let root_text = root.display().to_string();
    let output = sandbox.run(&["telegram", "trim", "50", "--archive", &root_text, "--json"]);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    let payload = json(&output);
    assert_eq!(payload["command"], "telegram_trim");
    assert_eq!(payload["applied"], false);
    let after = std::fs::read(root.join("banks_-1001000000001/2026-11_001.jsonl")).unwrap();
    assert_eq!(before, after, "a preview changes nothing");
}

#[test]
fn a_share_other_than_25_50_or_75_is_a_usage_error() {
    let sandbox = Sandbox::new();
    let output = sandbox.run(&["telegram", "trim", "30"]);
    assert_eq!(output.status.code(), Some(2), "{}", stderr(&output));
}

#[test]
fn a_check_finds_a_stale_state_and_a_repair_rebuilds_it() {
    let sandbox = Sandbox::new();
    let root = archive(&sandbox).display().to_string();
    let output = sandbox.run(&["telegram", "check", "--archive", &root, "--json"]);
    assert_eq!(
        output.status.code(),
        Some(1),
        "an error found fails the command"
    );
    let payload = json(&output);
    assert_eq!(payload["command"], "telegram_check");
    assert_eq!(
        payload["errors"], true,
        "the part is missing from state.json"
    );
    let repaired = sandbox.run(&["telegram", "check", "--repair", "--archive", &root]);
    assert!(repaired.status.code().is_some(), "{}", stderr(&repaired));
    let again = sandbox.run(&["telegram", "check", "--archive", &root, "--json"]);
    assert_eq!(again.status.code(), Some(0), "{}", stdout(&again));
    assert_eq!(json(&again)["errors"], false);
}

#[test]
fn the_library_lists_in_json_inside_an_object() {
    let sandbox = Sandbox::new();
    let output = sandbox.run(&["telegram", "library", "add", "@banks_uy", "--json"]);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    let payload = json(&output);
    assert_eq!(payload["command"], "telegram_library");
    assert_eq!(payload["library"][0]["reference"], "@banks_uy");
}

#[test]
fn backfill_deeper_lowers_the_floor_of_the_named_chat() {
    let sandbox = Sandbox::new();
    let root = archive(&sandbox);
    let root_text = root.display().to_string();
    let output = sandbox.run(&[
        "telegram",
        "backfill",
        "--deeper",
        "--chat",
        "@banks_uy",
        "--archive",
        &root_text,
        "--json",
    ]);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert_eq!(json(&output)["chats"][0], -1001000000001_i64);
    let state = std::fs::read_to_string(root.join("banks_-1001000000001/state.json")).unwrap();
    assert!(
        state.contains("\"done\":false") || state.contains("\"done\": false"),
        "{state}"
    );
}

#[test]
fn an_unknown_chat_is_named_in_the_error() {
    let sandbox = Sandbox::new();
    let root = archive(&sandbox).display().to_string();
    let output = sandbox.run(&[
        "telegram",
        "export-json",
        "--chat",
        "nowhere",
        "--archive",
        &root,
    ]);
    assert_eq!(output.status.code(), Some(1));
    assert!(stderr(&output).contains("nowhere"), "{}", stderr(&output));
}

#[test]
fn an_export_leaves_sender_names_out_unless_asked() {
    let sandbox = Sandbox::new();
    let root = archive(&sandbox);
    let out = sandbox.out.path().join("banks.json");
    let (root_text, out_text) = (root.display().to_string(), out.display().to_string());
    let output = sandbox.run(&[
        "telegram",
        "export-json",
        "--chat",
        "Banks",
        "--out",
        &out_text,
        "--archive",
        &root_text,
    ]);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert!(
        stdout(&output).contains("3 record(s)"),
        "{}",
        stdout(&output)
    );
    let written = std::fs::read_to_string(&out).unwrap();
    assert!(
        !written.contains("Ana Example"),
        "names stay out by default"
    );
}

#[test]
fn the_chatimport_import_shows_a_preview_and_writes_nothing() {
    let sandbox = Sandbox::new();
    let source = sandbox.out.path().join("ChatImport");
    std::fs::create_dir_all(&source).unwrap();
    std::fs::write(
        source.join("config.toml"),
        "[telegram]\napi_id = 777\napi_hash = \"feedfacefeedfacefeedfacefeedface\"\n",
    )
    .unwrap();
    let source_text = source.display().to_string();
    let output = sandbox.run(&[
        "telegram",
        "import-chatimport",
        "--config-dir",
        &source_text,
        "--json",
    ]);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    let payload = json(&output);
    assert_eq!(payload["applied"], false);
    assert_eq!(payload["api_hash"], true);
    assert!(
        !stdout(&output).contains("feedface"),
        "the hash is never printed"
    );
    let status = sandbox.run(&["telegram", "status", "--json"]);
    assert_eq!(json(&status)["api_id"], serde_json::Value::Null);
}

/// Points the application at an invented archive the way a person moving from ChatImport
/// would: `import-chatimport --yes` with a `root_dir` (no `api_hash`, so the system's
/// credential store is never touched).
pub(crate) fn archive_set_through_the_import(sandbox: &Sandbox) {
    let base = sandbox.out.path().join("desktop");
    std::fs::create_dir_all(&base).unwrap();
    std::fs::rename(archive(sandbox), base.join("ChatImport")).unwrap();
    let source = sandbox.out.path().join("chatimport-config");
    std::fs::create_dir_all(&source).unwrap();
    std::fs::write(
        source.join("config.toml"),
        format!("[output]\nroot_dir = {:?}\n", base.display().to_string()),
    )
    .unwrap();
    let source_text = source.display().to_string();
    let imported = sandbox.run(&[
        "telegram",
        "import-chatimport",
        "--config-dir",
        &source_text,
        "--yes",
        "--json",
    ]);
    assert_eq!(imported.status.code(), Some(0), "{}", stderr(&imported));
    assert!(json(&imported)["archive_root"].is_string());
}

#[test]
fn an_agent_searches_the_archive_through_mcp_without_sender_names() {
    let sandbox = Sandbox::new();
    archive_set_through_the_import(&sandbox);
    let (responses, _stderr, code) = crate::mcp_session(
        &sandbox,
        &[
            crate::rpc(1, "initialize", serde_json::json!({})),
            crate::rpc(
                2,
                "tools/call",
                serde_json::json!({"name": "telegram_list_sources", "arguments": {}}),
            ),
            crate::rpc(
                3,
                "tools/call",
                serde_json::json!({
                    "name": "telegram_search",
                    "arguments": {"query": "bank", "period": "2026-11"}
                }),
            ),
        ],
    );
    assert_eq!(code, 0);
    let sources = &responses[1]["result"];
    assert_eq!(sources["isError"], false, "{sources:#}");
    assert!(sources.to_string().contains("Banks"), "{sources:#}");
    let found = &responses[2]["result"];
    assert_eq!(found["isError"], false, "{found:#}");
    let text = found.to_string();
    assert!(text.contains("[c:-1001000000001:"), "{text}");
    assert!(
        !text.contains("Ana Example"),
        "no sender name reaches an agent"
    );
}

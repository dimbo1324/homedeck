//! `homedeck knowledge packs` and `notes` through the binary, over the invented archive of
//! `knowledge.rs`: one chat, three messages in November 2026.

use std::path::{Path, PathBuf};

use crate::knowledge::archive;
use crate::{Sandbox, json, stderr};

const PART: &str = "banks_-1001000000001/2026-11_001.jsonl";

fn run(sandbox: &Sandbox, root: &Path, args: &[&str]) -> std::process::Output {
    let root = root.display().to_string();
    let mut all = vec!["knowledge"];
    all.extend_from_slice(args);
    all.extend_from_slice(&["--archive", &root, "--json"]);
    sandbox.run(&all)
}

fn ok(sandbox: &Sandbox, root: &Path, args: &[&str]) -> serde_json::Value {
    let output = run(sandbox, root, args);
    assert_eq!(
        output.status.code(),
        Some(0),
        "{args:?}: {}",
        stderr(&output)
    );
    json(&output)
}

fn move_out(sandbox: &Sandbox, root: &Path, extra: &[&str]) -> std::process::Output {
    let mut args = vec!["packs", "move-out", "--title", "Old", "--before", "2026-12"];
    args.extend_from_slice(extra);
    run(sandbox, root, &args)
}

fn files_named(base: &Path, name: &str) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut folders = vec![base.to_path_buf()];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(&folder).into_iter().flatten().flatten() {
            let path = entry.path();
            let kind = entry.file_type().unwrap();
            if kind.is_dir() {
                folders.push(path);
            } else if path.file_name().is_some_and(|n| n == name) {
                found.push(path);
            }
        }
    }
    found
}

#[test]
fn a_pack_is_created_exported_imported_and_verified() {
    let sandbox = Sandbox::new();
    let root = archive(&sandbox);
    let before = std::fs::read(root.join(PART)).unwrap();

    let created = ok(&sandbox, &root, &["packs", "create", "--title", "November"]);
    assert_eq!(created["command"], "knowledge_packs_create");
    let id = created["pack"]["id"].as_str().unwrap().to_string();
    assert_eq!(created["pack"]["records"], 3);
    assert_eq!(
        std::fs::read(root.join(PART)).unwrap(),
        before,
        "the archive is only read"
    );

    let listed = ok(&sandbox, &root, &["packs", "list"]);
    assert!(
        listed["packs"].is_array(),
        "an object, never a bare list: {listed}"
    );
    assert_eq!(listed["packs"][0]["id"], id.as_str());
    assert_eq!(listed["packs"][0]["mounted"], false);

    let file = sandbox
        .out
        .path()
        .join("november.zip")
        .display()
        .to_string();
    let exported = ok(&sandbox, &root, &["packs", "export", &id, "--out", &file]);
    assert_eq!(exported["applied"], true);
    assert!(Path::new(&file).is_file());

    let removed = ok(&sandbox, &root, &["packs", "remove", &id, "--yes"]);
    assert_eq!(removed["applied"], true);
    assert!(
        ok(&sandbox, &root, &["packs", "list"])["packs"]
            .as_array()
            .unwrap()
            .is_empty()
    );

    let imported = ok(&sandbox, &root, &["packs", "import", &file]);
    assert_eq!(imported["pack"]["id"], id.as_str());
    let verified = ok(&sandbox, &root, &["packs", "verify", &id]);
    assert_eq!(verified["clean"], true);
    assert_eq!(verified["changed"].as_array().unwrap().len(), 0);

    let again = run(&sandbox, &root, &["packs", "import", &file]);
    assert_eq!(
        again.status.code(),
        Some(1),
        "an id that is there is never replaced"
    );

    let part = root.join("_packs").join(&id).join("archive").join(PART);
    std::fs::write(&part, b"changed").unwrap();
    let broken = run(&sandbox, &root, &["packs", "verify", &id]);
    assert_eq!(broken.status.code(), Some(1), "{}", stderr(&broken));
    let report = json(&broken);
    assert_eq!(report["clean"], false);
    assert_eq!(report["changed"].as_array().unwrap().len(), 1);
}

#[test]
fn a_move_out_shows_what_it_would_do_until_yes() {
    let sandbox = Sandbox::new();
    let root = archive(&sandbox);
    let before = std::fs::read(root.join(PART)).unwrap();

    let preview = move_out(&sandbox, &root, &[]);
    assert_eq!(preview.status.code(), Some(0), "{}", stderr(&preview));
    let payload = json(&preview);
    assert_eq!(payload["command"], "knowledge_packs_move_out");
    assert_eq!(payload["applied"], false);
    assert_eq!(payload["parts"], 1);
    assert_eq!(payload["records"], 3);
    assert_eq!(payload["chats"][0]["title"], "Banks");
    assert_eq!(
        std::fs::read(root.join(PART)).unwrap(),
        before,
        "a preview changes nothing"
    );
    assert!(!root.join("_packs").exists());
    assert!(!root.join("_trim_log.jsonl").exists());

    let done = move_out(&sandbox, &root, &["--yes"]);
    assert_eq!(done.status.code(), Some(0), "{}", stderr(&done));
    let payload = json(&done);
    assert_eq!(payload["applied"], true);
    assert!(payload["pack"]["id"].is_string());
    assert!(!root.join(PART).exists(), "the part left the archive");
    assert!(root.join("_trim_log.jsonl").is_file());
    let state = std::fs::read_to_string(root.join("banks_-1001000000001/state.json")).unwrap();
    assert!(state.contains("\"floor_reason\": \"packed\""), "{state}");
}

#[test]
fn a_move_out_while_the_archive_is_held_is_busy_and_changes_nothing() {
    let sandbox = Sandbox::new();
    let root = archive(&sandbox);
    let _held = homedeck_chats::lock::ArchiveLock::acquire(&root).unwrap();
    let output = move_out(&sandbox, &root, &["--yes"]);
    assert_eq!(output.status.code(), Some(4), "{}", stderr(&output));
    assert!(root.join(PART).is_file());
}

#[test]
fn notes_search_on_an_empty_file_finds_nothing_and_creates_nothing() {
    let sandbox = Sandbox::new();
    for args in [
        &["knowledge", "notes", "search", "bank"][..],
        &["knowledge", "notes", "list"][..],
    ] {
        let output = sandbox.run(&[args, &["--json"]].concat());
        assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
        let payload = json(&output);
        assert_eq!(payload["notes"].as_array().unwrap().len(), 0, "{payload}");
    }
    let missing = sandbox.run(&["knowledge", "notes", "show", "nope"]);
    assert_eq!(missing.status.code(), Some(1));
    assert!(files_named(sandbox.home.path(), "knowledge.sqlite").is_empty());
}

#[test]
fn notes_are_created_searched_marked_outdated_and_deleted_on_request() {
    let sandbox = Sandbox::new();
    let created = sandbox.run(&[
        "knowledge",
        "notes",
        "create",
        "--title",
        "Old rule",
        "--body",
        "A bank needed a cedula",
        "--tag",
        "banks",
        "--source",
        "c:-1001000000001:1",
        "--valid-to",
        "2020-01-01",
        "--json",
    ]);
    assert_eq!(created.status.code(), Some(0), "{}", stderr(&created));
    let id = json(&created)["id"].as_str().unwrap().to_string();
    assert_eq!(
        files_named(sandbox.home.path(), "knowledge.sqlite").len(),
        1
    );

    let found = json(&sandbox.run(&["knowledge", "notes", "search", "CEDULA", "--json"]));
    assert_eq!(found["notes"][0]["outdated"], true);
    assert_eq!(found["notes"][0]["sources"][0], "c:-1001000000001:1");
    let current = json(&sandbox.run(&[
        "knowledge",
        "notes",
        "search",
        "cedula",
        "--current-only",
        "--json",
    ]));
    assert!(current["notes"].as_array().unwrap().is_empty());
    let shown = json(&sandbox.run(&["knowledge", "notes", "show", &id, "--json"]));
    assert_eq!(shown["body"], "A bank needed a cedula");

    let preview = json(&sandbox.run(&["knowledge", "notes", "delete", &id, "--json"]));
    assert_eq!(preview["applied"], false);
    assert_eq!(
        json(&sandbox.run(&["knowledge", "notes", "list", "--json"]))["notes"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    let deleted = json(&sandbox.run(&["knowledge", "notes", "delete", &id, "--yes", "--json"]));
    assert_eq!(deleted["applied"], true);
    assert!(
        json(&sandbox.run(&["knowledge", "notes", "list", "--json"]))["notes"]
            .as_array()
            .unwrap()
            .is_empty()
    );

    let bad = sandbox.run(&[
        "knowledge",
        "notes",
        "create",
        "--title",
        "t",
        "--body",
        "b",
        "--source",
        "nonsense",
    ]);
    assert_eq!(bad.status.code(), Some(1));
}

#[test]
fn a_search_finds_a_message_that_lives_only_in_a_mounted_pack() {
    let sandbox = Sandbox::new();
    let root = archive(&sandbox);
    let moved = json(&move_out(&sandbox, &root, &["--yes"]));
    let id = moved["pack"]["id"].as_str().unwrap().to_string();

    let search = |query: &str| ok(&sandbox, &root, &["search", query, "--zone", "UTC"]);
    assert_eq!(
        search("wine")["total"],
        0,
        "the live archive no longer has it"
    );

    let mounted = ok(&sandbox, &root, &["packs", "mount", &id]);
    assert_eq!(mounted["pack"]["mounted"], true);
    let found = search("wine");
    assert_eq!(found["total"], 1, "{found}");
    assert_eq!(found["hits"][0]["msg_id"], 3);
    assert_eq!(found["skipped_packs"].as_array().unwrap().len(), 0);
    let listed = ok(&sandbox, &root, &["packs", "list"]);
    assert_eq!(listed["packs"][0]["mounted"], true);

    let context = ok(
        &sandbox,
        &root,
        &["context", "@banks_uy", "2", "--before", "1", "--after", "1"],
    );
    assert_eq!(context["messages"].as_array().unwrap().len(), 3);

    assert_eq!(
        ok(&sandbox, &root, &["packs", "unmount", &id])["id"],
        id.as_str()
    );
    assert_eq!(search("wine")["total"], 0);
    assert!(
        root.join("_packs").join(&id).join("pack.toml").is_file(),
        "its files stay"
    );

    let missing = run(&sandbox, &root, &["packs", "unmount", &id]);
    assert_eq!(missing.status.code(), Some(1));
}

#[test]
fn a_pack_that_is_gone_is_reported_and_the_search_goes_on() {
    let sandbox = Sandbox::new();
    let root = archive(&sandbox);
    let id = json(&move_out(&sandbox, &root, &["--yes"]))["pack"]["id"]
        .as_str()
        .unwrap()
        .to_string();
    ok(&sandbox, &root, &["packs", "mount", &id]);
    std::fs::rename(
        root.join("_packs").join(&id),
        sandbox.out.path().join("away"),
    )
    .unwrap();
    let output = run(&sandbox, &root, &["search", "wine"]);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert!(
        stderr(&output).contains("is not searched"),
        "{}",
        stderr(&output)
    );
    assert_eq!(json(&output)["total"], 0);
}

#[test]
fn export_with_remove_shows_what_it_would_do_until_yes() {
    let sandbox = Sandbox::new();
    let root = archive(&sandbox);
    let id = ok(&sandbox, &root, &["packs", "create", "--title", "November"])["pack"]["id"]
        .as_str()
        .unwrap()
        .to_string();
    let file = sandbox.out.path().join("n.zip").display().to_string();
    let preview = ok(
        &sandbox,
        &root,
        &["packs", "export", &id, "--out", &file, "--remove"],
    );
    assert_eq!(preview["applied"], false);
    assert!(!Path::new(&file).exists());
    assert!(root.join("_packs").join(&id).is_dir());
    let done = ok(
        &sandbox,
        &root,
        &["packs", "export", &id, "--out", &file, "--remove", "--yes"],
    );
    assert_eq!(
        (done["applied"].clone(), done["removed"].clone()),
        (true.into(), true.into())
    );
    assert!(Path::new(&file).is_file());
    assert!(!root.join("_packs").join(&id).exists());
}

#[test]
fn an_agent_reaches_a_mounted_pack_through_mcp() {
    let sandbox = Sandbox::new();
    crate::telegram::archive_set_through_the_import(&sandbox);
    let root = sandbox.out.path().join("desktop").join("ChatImport");
    let id = json(&move_out(&sandbox, &root, &["--yes"]))["pack"]["id"]
        .as_str()
        .unwrap()
        .to_string();
    ok(&sandbox, &root, &["packs", "mount", &id]);
    let (responses, _stderr, code) = crate::mcp_session(
        &sandbox,
        &[
            crate::rpc(1, "initialize", serde_json::json!({})),
            crate::rpc(
                2,
                "tools/call",
                serde_json::json!({
                    "name": "telegram_search",
                    "arguments": {"query": "wine", "period": "2026-11"}
                }),
            ),
        ],
    );
    assert_eq!(code, 0);
    let found = &responses[1]["result"];
    assert_eq!(found["isError"], false, "{found:#}");
    assert!(
        found.to_string().contains("[c:-1001000000001:3]"),
        "{found:#}"
    );
}

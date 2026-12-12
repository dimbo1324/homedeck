//! Trimming against folders ChatImport trimmed itself, then the export and the check.

mod support;
mod support_folders;

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use homedeck_chats::export::{default_export_path, export_json};
use homedeck_chats::integrity::{CheckIssue, Severity, check, repair};
use homedeck_chats::lock::ArchiveLock;
use homedeck_chats::state::load_state;
use homedeck_chats::trim::{TrimmedPart, Trimmer, preview_percent};
use homedeck_chats::writer::{ChunkWriter, FixedClock};
use homedeck_chats::{ChatsError, MessageRecord, Record, UtcSeconds};
use serde_json::{Value, json};
use support::{case, fixtures_dir, index};
use support_folders::{CHAT, NOW, clock, delete, line, message, new_state};

type Tree = BTreeMap<String, Vec<u8>>;

fn tree(root: &Path) -> Tree {
    fn collect(folder: &Path, prefix: &str, found: &mut Tree) {
        for entry in fs::read_dir(folder).expect("a folder") {
            let entry = entry.expect("an entry");
            let name = format!("{prefix}{}", entry.file_name().to_string_lossy());
            if entry.file_type().expect("a type").is_dir() {
                collect(&entry.path(), &format!("{name}/"), found);
            } else if name != "_homedeck.lock" {
                found.insert(name, fs::read(entry.path()).expect("a file"));
            }
        }
    }
    let mut found = Tree::new();
    collect(root, "", &mut found);
    found
}

fn fixture(role: &Value) -> Tree {
    tree(
        &fixtures_dir()
            .join("trim")
            .join(role.as_str().expect("a path")),
    )
}

fn fixture_json(role: &Value) -> Value {
    let path = fixtures_dir()
        .join("trim")
        .join(role.as_str().expect("a path"));
    serde_json::from_slice(&fs::read(path).expect("a file")).expect("JSON")
}

fn place(files: &Tree, root: &Path) {
    for (name, bytes) in files {
        let path = root.join(name);
        fs::create_dir_all(path.parent().expect("a parent")).expect("create");
        fs::write(path, bytes).expect("write");
    }
}

fn part_json(part: &TrimmedPart) -> Value {
    json!({
        "chat_id": part.chat_id,
        "part": part.part,
        "records": part.records,
        "first_id": part.first_id,
        "last_id": part.last_id,
        "bytes": part.bytes,
    })
}

fn error_name(error: &ChatsError) -> &'static str {
    match error {
        ChatsError::InvalidPercent { .. } => "invalid_pct",
        ChatsError::UnknownChat { .. } => "unknown_chat",
        other => panic!("an error the fixtures do not know: {other}"),
    }
}

/// Runs the case; the outcome in the shape of the fixture's report, result or preview.
fn run(case: &Value, root: &Path) -> Result<Value, ChatsError> {
    let params = &case["params"];
    let now = UtcSeconds::parse(params["now"].as_str().expect("now")).expect("a date");
    let lock = ArchiveLock::acquire(root).expect("free");
    let trimmer = Trimmer::new(&lock, FixedClock(now));
    let pct = params["pct"].as_u64().map(|pct| pct as u8);
    let chat_id = params["chat_id"].as_i64();
    match case["operation"].as_str().expect("an operation") {
        "trim_percent" => {
            let report = trimmer.trim_percent(pct.expect("pct"), chat_id)?;
            assert!(report.media_left.is_empty());
            let per_chat: serde_json::Map<String, Value> = report
                .per_chat
                .iter()
                .map(|(chat, records)| (chat.to_string(), json!(records)))
                .collect();
            Ok(json!({
                "deleted_parts": report.deleted_parts.iter().map(part_json).collect::<Vec<_>>(),
                "trimmed_records": report.trimmed_records,
                "freed_bytes": report.freed_bytes,
                "per_chat": per_chat,
            }))
        }
        "delete_oldest_part" => {
            let days = params["protect_recent_days"].as_u64().expect("days") as u32;
            let part = trimmer.delete_oldest_part(days)?;
            Ok(part.as_ref().map_or(Value::Null, part_json))
        }
        "preview_percent" => {
            let preview = preview_percent(root, pct.expect("pct"), chat_id)?;
            let chats: Vec<Value> = preview
                .chats
                .iter()
                .map(|chat| {
                    json!({
                        "chat_id": chat.chat_id,
                        "title": chat.title,
                        "records_total": chat.records_total,
                        "records_deleted": chat.records_deleted,
                        "parts_deleted": chat.parts_deleted,
                        "bytes_freed": chat.bytes_freed,
                        "oldest_after": chat.oldest_after.map(UtcSeconds::format_z),
                    })
                })
                .collect();
            Ok(json!({
                "pct": preview.pct,
                "records_deleted": preview.records_deleted(),
                "parts_deleted": preview.parts_deleted(),
                "bytes_freed": preview.bytes_freed(),
                "chats": chats,
            }))
        }
        other => panic!("unknown operation {other}"),
    }
}

fn check_case(case: &Value) -> Tree {
    let id = case["id"].as_str().expect("an id");
    let home = tempfile::tempdir().expect("home");
    let before = fixture(&case["input"]["root"]);
    place(&before, home.path());

    let outcome = run(case, home.path());

    let expected = &case["expected"];
    let error = outcome.as_ref().err().map(error_name);
    assert_eq!(error, expected["error"].as_str(), "{id}");
    if let Some(role) = ["report", "result", "preview"]
        .iter()
        .find(|key| expected.get(**key).is_some())
    {
        assert_eq!(
            outcome.expect("no error"),
            fixture_json(&expected[*role]),
            "{id}"
        );
    }
    let after = tree(home.path());
    let wanted = if expected["root"].is_null() {
        before
    } else {
        fixture(&expected["root"])
    };
    assert_eq!(
        after.keys().collect::<Vec<_>>(),
        wanted.keys().collect::<Vec<_>>(),
        "{id}"
    );
    for (name, bytes) in &wanted {
        assert_eq!(
            String::from_utf8_lossy(&after[name]),
            String::from_utf8_lossy(bytes),
            "{id}: {name}"
        );
    }
    after
}

#[test]
fn every_trim_scenario_leaves_the_archive_chatimport_left() {
    let set = index("trim");
    let cases = set["cases"].as_array().expect("cases");
    assert_eq!(cases.len(), 16);
    for case in cases {
        check_case(case);
    }
}

#[test]
fn trim_log_line_uses_python_default_separators() {
    let after = check_case(case(&index("trim"), "trim_25_all_chats"));
    let log = String::from_utf8_lossy(&after["_trim_log.jsonl"]).into_owned();
    let last = log.lines().last().expect("a line");
    assert!(last.starts_with("{\"when\": \"2026-12-01T04:00:13Z\", \"kind\": \"manual\", "));
}

#[test]
fn the_oldest_part_deletion_never_touches_the_last_30_days() {
    let set = index("trim");
    check_case(case(&set, "disk_trim_spares_the_last_30_days"));
    check_case(case(
        &set,
        "disk_trim_spares_a_part_that_reaches_the_cutoff",
    ));
}

/// Two months with media for messages 1, 2 and 5.
fn archive(root: &Path) -> std::path::PathBuf {
    let folder = root.join(format!("example_group_{CHAT}"));
    let records: Vec<Record> = [
        (1, "2026-10-01"),
        (2, "2026-10-02"),
        (3, "2026-11-01"),
        (4, "2026-11-02"),
        (5, "2026-11-03"),
        (6, "2026-11-04"),
        (7, "2026-11-05"),
        (8, "2026-11-06"),
    ]
    .iter()
    .map(|(id, day)| {
        Record::Message(MessageRecord {
            sender_name: Some("Ana Example".to_string()),
            sender_username: Some("ana_example".to_string()),
            ..message(*id, day)
        })
    })
    .collect();
    ChunkWriter::new(&folder, 1_000_000, clock())
        .append(&new_state(), &records)
        .expect("written");
    for (month, name) in [
        ("2026-10", "1.jpg"),
        ("2026-10", "2_1.jpg"),
        ("2026-11", "5.jpg"),
    ] {
        let path = folder.join("media").join(month).join(name);
        fs::create_dir_all(path.parent().expect("a parent")).expect("create");
        fs::write(path, b"picture").expect("write");
    }
    folder
}

#[test]
fn trim_25_removes_whole_parts_and_cuts_the_boundary_part() {
    let home = tempfile::tempdir().expect("home");
    let folder = archive(home.path());
    let lock = ArchiveLock::acquire(home.path()).expect("free");
    let trimmer = Trimmer::new(&lock, clock());

    let report = trimmer.trim_percent(50, None).expect("trimmed");

    assert_eq!(report.deleted_parts.len(), 1, "October goes whole");
    assert_eq!(report.trimmed_records, 4);
    let state = load_state(&folder).expect("readable").expect("a state");
    assert_eq!(state.floor_id, 5);
    assert_eq!(state.floor_reason.as_deref(), Some("manual_trim_50"));
    assert_eq!(state.chunks.keys().collect::<Vec<_>>(), ["2026-11_001"]);
    assert!(
        check(home.path())
            .expect("checked")
            .iter()
            .all(|i| i.severity == Severity::Info)
    );
}

#[test]
fn trim_deletes_the_media_of_removed_messages() {
    let home = tempfile::tempdir().expect("home");
    let folder = archive(home.path());
    let lock = ArchiveLock::acquire(home.path()).expect("free");
    Trimmer::new(&lock, clock())
        .trim_percent(50, None)
        .expect("trimmed");
    assert!(!folder.join("media/2026-10").exists());
    assert!(folder.join("media/2026-11/5.jpg").exists());
}

#[test]
fn export_keeps_the_previous_file_when_a_part_cannot_be_read() {
    let home = tempfile::tempdir().expect("home");
    let folder = archive(home.path());
    let report = export_json(&folder, None, true).expect("exported");
    assert_eq!((report.records, report.skipped), (8, 0));
    let first = fs::read(&report.path).expect("read");

    // Not UTF-8 is skipped as a broken line, so the part itself has to be unreadable.
    let part = folder.join("2026-11_001.jsonl");
    fs::write(&part, b"").expect("write");
    let outcome = with_unreadable(&part, || export_json(&folder, None, true));

    assert!(matches!(outcome, Err(ChatsError::Io { .. })), "{outcome:?}");
    assert_eq!(fs::read(&report.path).expect("read"), first);
    let exports = report.path.parent().expect("a folder");
    assert_eq!(fs::read_dir(exports).expect("list").count(), 1);
}

#[cfg(windows)]
fn with_unreadable<T>(path: &Path, action: impl FnOnce() -> T) -> T {
    use std::os::windows::fs::OpenOptionsExt;
    let _held = fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(path)
        .expect("held");
    action()
}

#[cfg(unix)]
fn with_unreadable<T>(path: &Path, action: impl FnOnce() -> T) -> T {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(0o000)).expect("chmod");
    let outcome = action();
    fs::set_permissions(path, fs::Permissions::from_mode(0o600)).expect("chmod");
    outcome
}

#[test]
fn export_refuses_a_month_whose_rewrite_was_interrupted() {
    let home = tempfile::tempdir().expect("home");
    let folder = archive(home.path());
    fs::write(folder.join(".2026-11.commit.json"), b"{}").expect("write");
    assert!(matches!(
        export_json(&folder, None, true),
        Err(ChatsError::RewritePending { .. })
    ));
    assert!(!default_export_path(&folder).exists());
}

#[test]
fn export_without_names_drops_names_and_raw() {
    let home = tempfile::tempdir().expect("home");
    let folder = archive(home.path());
    let part = folder.join("2026-11_001.jsonl");
    let mut bytes = fs::read(&part).expect("read");
    let mut with_raw = line(&message(9, "2026-11-07"));
    with_raw.truncate(with_raw.len() - 2);
    with_raw.extend_from_slice(b",\"raw\":{\"secret\":\"Ana Example\"}}\n");
    bytes.extend_from_slice(&with_raw);
    bytes.extend_from_slice(b"not json\n");
    fs::write(&part, bytes).expect("write");

    let shared = home.path().join("shared.json");
    let report = export_json(&folder, Some(&shared), false).expect("exported");
    assert_eq!((report.records, report.skipped), (9, 1));
    let text = fs::read_to_string(&shared).expect("read");
    assert!(
        !text.contains("Ana Example") && !text.contains("ana_example") && !text.contains("raw")
    );
    let array: Vec<Value> = serde_json::from_str(&text).expect("one JSON array");
    assert_eq!(array.len(), 9);
    assert!(array[0]["sender_name"].is_null());

    export_json(&folder, Some(&shared), true).expect("exported");
    let array: Vec<Value> =
        serde_json::from_slice(&fs::read(&shared).expect("read")).expect("one JSON array");
    assert_eq!(array[8]["raw"]["secret"], "Ana Example");
    assert_eq!(array[0]["sender_name"], "Ana Example");
}

fn messages(issues: &[CheckIssue], severity: Severity) -> Vec<&str> {
    issues
        .iter()
        .filter(|issue| issue.severity == severity)
        .map(|issue| issue.message.as_str())
        .collect()
}

#[test]
fn the_check_names_every_difference_and_the_repair_removes_what_it_can() {
    let home = tempfile::tempdir().expect("home");
    let folder = archive(home.path());
    assert!(messages(&check(home.path()).expect("checked"), Severity::Error).is_empty());

    let part = folder.join("2026-11_001.jsonl");
    let mut bytes = fs::read(&part).expect("read");
    bytes.extend_from_slice(&line(&message(9, "2026-11-07")));
    bytes.extend_from_slice(b"{\"v\":1,\"ki");
    fs::write(&part, bytes).expect("write");
    fs::remove_file(folder.join("2026-10_001.jsonl")).expect("remove");
    fs::write(folder.join(".state.json.1.tmp"), b"").expect("write");
    fs::write(folder.join("notes.jsonl"), b"").expect("write");
    fs::create_dir(home.path().join("holiday")).expect("create");

    let before = tree(home.path());
    let found = check(home.path()).expect("checked");
    assert_eq!(tree(home.path()), before, "a check changes nothing");
    let errors = messages(&found, Severity::Error).join("\n");
    for expected in [
        "2026-10_001: listed in state.json but the file is missing",
        "2026-11_001.jsonl: 1 unparsable line(s)",
        "2026-11_001: state.json has 6 records, the file has 7",
        "last_id 8 is below the highest id 9 in the files",
    ] {
        assert!(errors.contains(expected), "{expected} is not in:\n{errors}");
    }
    let warnings = messages(&found, Severity::Warning).join("\n");
    assert!(warnings.contains("notes.jsonl") && warnings.contains("not a chat folder"));

    let lock = ArchiveLock::acquire(home.path()).expect("free");
    let repaired = repair(&lock, NOW).expect("repaired");
    assert!(
        messages(&repaired, Severity::Error).is_empty(),
        "{repaired:?}"
    );
    assert!(
        messages(&repaired, Severity::Info)
            .iter()
            .any(|message| message.starts_with("repaired: 2026-10_001"))
    );
    assert!(folder.join("notes.jsonl").exists(), "a foreign file stays");
    let state = load_state(&folder).expect("readable").expect("a state");
    assert_eq!((state.last_id, state.floor_id), (9, 3));
}

#[test]
fn a_hostile_media_path_is_never_looked_up_outside_the_chat() {
    let home = tempfile::tempdir().expect("home");
    let folder = archive(home.path());
    fs::write(home.path().join("outside.jpg"), b"x").expect("write");
    let saved = format!(
        "{{\"v\":1,\"kind\":\"media_saved\",\"chat_id\":{CHAT},\"msg_id\":8,\"file\":\"../outside.jpg\",\"fetched_at\":\"2026-11-20T10:00:00Z\"}}\n"
    );
    let part = folder.join("2026-11_001.jsonl");
    let mut bytes = fs::read(&part).expect("read");
    bytes.extend_from_slice(saved.as_bytes());
    fs::write(&part, bytes).expect("write");
    let found = check(home.path()).expect("checked");
    assert!(messages(&found, Severity::Warning).contains(&"1 saved media file(s) are missing"));
}

#[test]
fn the_store_opens_appends_and_recovers_one_chat() {
    let home = tempfile::tempdir().expect("home");
    let mut store = homedeck_chats::store::ChatStore::new(
        home.path(),
        CHAT,
        format!("example_group_{CHAT}"),
        1_000_000,
        clock(),
    );
    assert!(store.load().expect("readable").is_none());
    assert!(matches!(store.require(), Err(ChatsError::StateGone { .. })));
    let state = store
        .open_or_create("Example Group", None)
        .expect("created");
    let state = store
        .append(
            &state,
            &[Record::Message(message(1, "2026-11-01")), delete(&[1])],
        )
        .expect("appended");
    let state = store
        .merge_month(&state, "2026-10", &[message(0, "2026-10-01")])
        .expect("merged");
    assert_eq!(state.chunks.len(), 2);
    assert_eq!(
        store.oldest_message_date(&state).expect("readable"),
        Some(message(0, "2026-10-01").date)
    );
    let folder = store.folder();
    let renamed = home.path().join("another_name");
    fs::rename(&folder, &renamed).expect("renamed by the owner");
    assert_eq!(store.require().expect("found by its id").last_id, 1);
    assert_eq!(store.folder(), renamed);

    fs::remove_file(renamed.join("state.json")).expect("remove");
    let rebuilt = store
        .open_or_create("Example Group", None)
        .expect("rebuilt");
    assert_eq!(rebuilt.chunks, state.chunks);
    assert_eq!(rebuilt.phase, "recover");
}

//! The writing side against folders written by ChatImport itself (sets `writer` and `recover`).

mod support;

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use homedeck_chats::month_commit::journal_path;
use homedeck_chats::reader::read_part_lines;
use homedeck_chats::recover::recover_chat;
use homedeck_chats::state::load_state;
use homedeck_chats::writer::{ChunkWriter, FixedClock};
use homedeck_chats::{ChatState, ChatsError, MessageRecord, Record, UtcSeconds};
use serde_json::Value;
use support::{case, fixtures_dir, index};

type Tree = BTreeMap<String, Vec<u8>>;

fn collect(folder: &Path, prefix: &str, tree: &mut Tree) {
    for entry in fs::read_dir(folder).expect("a folder") {
        let entry = entry.expect("an entry");
        let name = format!("{prefix}{}", entry.file_name().to_string_lossy());
        if entry.file_type().expect("a file type").is_dir() {
            collect(&entry.path(), &format!("{name}/"), tree);
        } else {
            tree.insert(name, fs::read(entry.path()).expect("a file"));
        }
    }
}

fn tree(folder: &Path) -> Tree {
    let mut found = Tree::new();
    if folder.is_dir() {
        collect(folder, "", &mut found);
    }
    found
}

fn fixture_tree(set: &str, role: &Value) -> Tree {
    role.as_str()
        .map_or_else(Tree::new, |path| tree(&fixtures_dir().join(set).join(path)))
}

fn place(files: &Tree, folder: &Path) {
    for (name, bytes) in files {
        let path = folder.join(name);
        fs::create_dir_all(path.parent().expect("a parent")).expect("create");
        fs::write(path, bytes).expect("write");
    }
}

fn assert_same(id: &str, actual: &Tree, expected: &Tree) {
    let names: Vec<_> = actual.keys().collect();
    let wanted: Vec<_> = expected.keys().collect();
    assert_eq!(names, wanted, "{id}: the files differ");
    for (name, bytes) in expected {
        assert_eq!(
            String::from_utf8_lossy(&actual[name]),
            String::from_utf8_lossy(bytes),
            "{id}: {name}"
        );
        assert_eq!(&actual[name], bytes, "{id}: {name}");
    }
}

fn now(params: &Value) -> UtcSeconds {
    UtcSeconds::parse(params["now"].as_str().expect("now")).expect("a date")
}

fn error_name(error: &ChatsError) -> &'static str {
    match error {
        ChatsError::PartMissing { .. } => "part_missing",
        ChatsError::TooManyParts { .. } => "too_many_parts",
        ChatsError::NoChatId { .. } => "no_chat_id",
        other => panic!("an error the fixtures do not know: {other}"),
    }
}

fn step_records(path: &Path) -> Vec<Record> {
    read_part_lines(path)
        .expect("the step's records")
        .into_iter()
        .map(|line| line.record.expect("a readable record"))
        .collect()
}

fn messages(records: &[Record]) -> Vec<MessageRecord> {
    records
        .iter()
        .map(|record| match record {
            Record::Message(message) => message.clone(),
            other => panic!("a month step holds messages only: {other:?}"),
        })
        .collect()
}

fn run_steps(folder: &Path, params: &Value) -> Result<(), ChatsError> {
    let now = now(params);
    let limit = params["max_chunk_bytes"].as_u64().expect("a limit");
    let writer = ChunkWriter::new(folder, limit, FixedClock(now));
    let fresh = &params["new_state_if_state_json_is_absent"];
    let mut state = load_state(folder)?.unwrap_or_else(|| {
        ChatState::new(
            fresh["chat_id"].as_i64().expect("a chat id"),
            fresh["title"].as_str().expect("a title"),
            fresh["username"].as_str(),
            now,
        )
    });
    for step in params["steps"].as_array().expect("steps") {
        let records = step_records(
            &fixtures_dir()
                .join("writer")
                .join(step["records"].as_str().expect("a path")),
        );
        let month = step["month"].as_str().unwrap_or_default();
        state = match step["op"].as_str().expect("an operation") {
            "append" => writer.append(&state, &records)?,
            "write_month" => writer.write_month(&state, month, &messages(&records))?,
            "merge_month" => writer.merge_month(&state, month, &messages(&records))?,
            other => panic!("unknown operation {other}"),
        };
    }
    Ok(())
}

fn check_writer_case(case: &Value) {
    let id = case["id"].as_str().expect("an id");
    let home = tempfile::tempdir().expect("a folder");
    let folder = home.path().join("chat");
    let before = fixture_tree("writer", &case["input"]["folder"]);
    place(&before, &folder);

    let outcome = run_steps(&folder, &case["params"]);

    let error = outcome.as_ref().err().map(error_name);
    assert_eq!(error, case["expected"]["error"].as_str(), "{id}");
    if id == "append_part_missing_after_another_month_was_written" {
        // ChatImport writes the earlier month before it refuses; here a refusal changes nothing.
        assert_same(id, &tree(&folder), &before);
    } else {
        assert_same(
            id,
            &tree(&folder),
            &fixture_tree("writer", &case["expected"]["folder"]),
        );
    }
}

fn check_recover_case(case: &Value) {
    let id = case["id"].as_str().expect("an id");
    let params = &case["params"];
    let home = tempfile::tempdir().expect("a folder");
    let folder = home
        .path()
        .join(params["folder_name"].as_str().expect("a name"));
    fs::create_dir_all(&folder).expect("create");
    place(&fixture_tree("recover", &case["input"]["folder"]), &folder);

    let outcome = recover_chat(
        &folder,
        now(params),
        params["fallback_chat_id"].as_i64(),
        params["fallback_title"].as_str(),
    );

    let error = outcome.as_ref().err().map(error_name);
    assert_eq!(error, case["expected"]["error"].as_str(), "{id}");
    assert_same(
        id,
        &tree(&folder),
        &fixture_tree("recover", &case["expected"]["folder"]),
    );
}

#[test]
fn every_writer_scenario_leaves_the_folder_chatimport_left() {
    let set = index("writer");
    let cases = set["cases"].as_array().expect("cases");
    assert_eq!(cases.len(), 27);
    cases.iter().for_each(check_writer_case);
}

#[test]
fn every_damaged_folder_is_recovered_like_chatimport_does() {
    let set = index("recover");
    let cases = set["cases"].as_array().expect("cases");
    assert_eq!(cases.len(), 33);
    cases.iter().for_each(check_recover_case);
}

#[test]
fn merge_month_keeps_existing_lines_byte_for_byte_and_skips_known_ids() {
    check_writer_case(case(
        &index("writer"),
        "merge_month_interleaves_and_keeps_existing_bytes",
    ));
    check_writer_case(case(&index("writer"), "merge_month_nothing_new"));
}

#[test]
fn raw_is_preserved_byte_for_byte_when_a_month_is_rewritten() {
    let set = index("writer");
    let merge = case(&set, "merge_month_interleaves_and_keeps_existing_bytes");
    let with_raw = |role: &Value| -> Vec<Vec<u8>> {
        fixture_tree("writer", role)
            .into_iter()
            .filter(|(name, _)| name.ends_with(".jsonl"))
            .flat_map(|(_, bytes)| {
                bytes
                    .split(|byte| *byte == b'\n')
                    .filter(|line| String::from_utf8_lossy(line).contains("\"raw\":"))
                    .map(<[u8]>::to_vec)
                    .collect::<Vec<_>>()
            })
            .collect()
    };
    let before = with_raw(&merge["input"]["folder"]);
    assert!(!before.is_empty(), "the scenario holds a line with raw");
    assert_eq!(before, with_raw(&merge["expected"]["folder"]));
    check_writer_case(merge);
}

#[test]
fn a_crash_after_staging_but_before_the_journal_leaves_the_old_month() {
    check_recover_case(case(&index("recover"), "crash_staged_without_journal"));
}

#[test]
fn a_crash_after_the_journal_is_finished_by_recovery() {
    check_recover_case(case(
        &index("recover"),
        "crash_journal_written_nothing_moved",
    ));
}

#[test]
fn a_crash_after_the_first_rename_is_finished_by_recovery() {
    check_recover_case(case(&index("recover"), "crash_after_the_first_rename"));
}

fn interrupted_rewrite() -> (tempfile::TempDir, Tree) {
    let set = index("recover");
    let interrupted = case(&set, "crash_after_the_first_rename");
    let before = fixture_tree("recover", &interrupted["input"]["folder"]);
    let home = tempfile::tempdir().expect("a folder");
    place(&before, home.path());
    (home, before)
}

#[test]
fn a_journal_that_cannot_be_read_stops_the_merge_and_keeps_the_staged_parts() {
    let (home, mut before) = interrupted_rewrite();
    let journal = journal_path(home.path(), "2026-11");
    fs::remove_file(&journal).expect("remove");
    fs::create_dir(&journal).expect("a folder in the journal's place cannot be read as a file");
    before.retain(|name, _| !name.ends_with(".commit.json"));
    let state = load_state(home.path()).expect("readable").expect("a state");

    let writer = ChunkWriter::new(home.path(), 1000, FixedClock(UtcSeconds(0)));
    let outcome = writer.merge_month(&state, "2026-11", &[]);

    assert!(matches!(outcome, Err(ChatsError::Io { .. })), "{outcome:?}");
    assert_same("unreadable journal", &tree(home.path()), &before);
}

#[cfg(windows)]
#[test]
fn recovery_refuses_while_another_program_holds_the_journal() {
    use std::os::windows::fs::OpenOptionsExt;

    let (home, before) = interrupted_rewrite();
    let journal = journal_path(home.path(), "2026-11");
    let held = fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(&journal)
        .expect("held");
    let outcome = recover_chat(home.path(), UtcSeconds(0), None, None);
    drop(held);

    assert!(matches!(outcome, Err(ChatsError::Io { .. })), "{outcome:?}");
    assert_same("held journal", &tree(home.path()), &before);
}

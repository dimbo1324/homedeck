//! `state.json` against bytes that ChatImport's own `save_state` wrote
//! (`tests/fixtures/foundation/generate.py`), and the three outcomes of reading it.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use homedeck_chats::state::{load_state, save_state, state_bytes};
use homedeck_chats::{BackfillState, ChatState, ChatsError, ChunkInfo, UtcSeconds};

fn at(text: &str) -> UtcSeconds {
    UtcSeconds::parse(text).expect("a valid test date")
}

fn fixture(name: &str) -> Vec<u8> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/foundation")
        .join(format!("{name}.json"));
    fs::read(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

fn state_empty() -> ChatState {
    ChatState {
        phase: "live".to_string(),
        ..ChatState::new(
            -1_001_234_567_890,
            "Bancos Uruguay",
            Some("bancos_uy"),
            at("2026-12-01T04:00:13Z"),
        )
    }
}

fn state_nulls() -> ChatState {
    ChatState {
        phase: "recover".to_string(),
        ..ChatState::new(7, "", None, at("2026-12-01T04:00:13Z"))
    }
}

fn state_full() -> ChatState {
    let chunk = |records, first_id, last_id, bytes| ChunkInfo {
        records,
        first_id,
        last_id,
        bytes,
    };
    ChatState {
        phase: "live".to_string(),
        last_id: 4823,
        floor_id: 3000,
        floor_reason: Some("deleted_by_hand".to_string()),
        last_recheck_at: Some(at("2026-12-01T04:00:12Z")),
        newest_date: Some(at("2026-11-30T15:04:05Z")),
        backfill: BackfillState {
            done: true,
            head_id: 4823,
            oldest_done_id: 3100,
            started_at: Some(at("2026-11-29T10:00:00Z")),
        },
        chunks: BTreeMap::from([
            ("2026-11_002".to_string(), chunk(5, 4300, 4823, 2000)),
            ("2026-10_001".to_string(), chunk(1200, 3100, 4300, 812_345)),
            ("2026-11_001".to_string(), chunk(0, 0, 0, 0)),
        ]),
        ..ChatState::new(
            -1_001_234_567_890,
            "Bancos \u{2028} \u{dc}ruguay \u{41f}\u{440}\u{438}\u{432}\u{435}\u{442} \u{1f600}",
            Some("bancos_uy"),
            at("2026-12-01T04:00:13Z"),
        )
    }
}

fn cases() -> Vec<(&'static str, ChatState)> {
    vec![
        ("state_empty", state_empty()),
        ("state_nulls", state_nulls()),
        ("state_full", state_full()),
    ]
}

fn write_state(folder: &Path, text: &[u8]) {
    fs::write(folder.join("state.json"), text).expect("write state.json");
}

#[test]
fn state_json_written_by_rust_matches_python_byte_for_byte() {
    for (name, state) in cases() {
        assert_eq!(state_bytes(&state), fixture(name), "{name}");
        let dir = tempfile::tempdir().expect("tempdir");
        save_state(dir.path(), &state).expect("save");
        assert_eq!(
            fs::read(dir.path().join("state.json")).expect("read"),
            fixture(name),
            "{name}"
        );
    }
}

#[test]
fn what_chatimport_wrote_loads_back_to_the_same_state() {
    for (name, state) in cases() {
        let dir = tempfile::tempdir().expect("tempdir");
        write_state(dir.path(), &fixture(name));
        assert_eq!(
            load_state(dir.path()).expect("readable"),
            Some(state),
            "{name}"
        );
    }
}

#[test]
fn saving_creates_the_folder_and_leaves_no_temporary_file() {
    let dir = tempfile::tempdir().expect("tempdir");
    let folder = dir.path().join("new_chat_5");
    save_state(&folder, &state_nulls()).expect("save");
    let names: Vec<_> = fs::read_dir(&folder)
        .expect("folder")
        .map(|entry| entry.expect("entry").file_name())
        .collect();
    assert_eq!(names, ["state.json"]);
}

#[test]
fn a_state_json_with_a_bom_is_read() {
    let dir = tempfile::tempdir().expect("tempdir");
    let mut text = vec![0xEF, 0xBB, 0xBF];
    text.extend(fixture("state_full"));
    write_state(dir.path(), &text);
    assert_eq!(
        load_state(dir.path()).expect("readable"),
        Some(state_full())
    );
}

#[test]
fn a_state_with_a_path_traversal_chunk_key_drops_that_key() {
    let dir = tempfile::tempdir().expect("tempdir");
    let text = r#"{"chat_id":5,"phase":"live","updated_at":"2026-12-01T04:00:13Z","chunks":{
        "../x":{"records":1,"first_id":1,"last_id":1,"bytes":1},
        "C:/evil":{"records":1,"first_id":1,"last_id":1,"bytes":1},
        "2026-11_000":{"records":1,"first_id":1,"last_id":1,"bytes":1},
        "2026-13_001":{"records":1,"first_id":1,"last_id":1,"bytes":1},
        "2026-11_001.jsonl":{"records":1,"first_id":1,"last_id":1,"bytes":1},
        "2026-11_002":{"records":2,"first_id":3,"last_id":4,"bytes":9}}}"#;
    write_state(dir.path(), text.as_bytes());
    let state = load_state(dir.path()).expect("readable").expect("a state");
    assert_eq!(state.chunks.keys().collect::<Vec<_>>(), ["2026-11_002"]);
}

#[test]
fn missing_fields_take_their_defaults() {
    let dir = tempfile::tempdir().expect("tempdir");
    write_state(
        dir.path(),
        br#"{"chat_id":5,"phase":"live","updated_at":"2026-12-01T04:00:13+00:00"}"#,
    );
    let state = load_state(dir.path()).expect("readable").expect("a state");
    assert_eq!(state.v, 1);
    assert_eq!(state.title, "");
    assert_eq!(state.username, None);
    assert_eq!((state.last_id, state.floor_id), (0, 0));
    assert_eq!(state.backfill, BackfillState::default());
    assert!(state.chunks.is_empty());
    assert_eq!(state.last_recheck_at, None);
}

#[test]
fn a_missing_or_broken_state_returns_none() {
    let dir = tempfile::tempdir().expect("tempdir");
    assert_eq!(
        load_state(dir.path()).expect("a missing file is not an error"),
        None
    );
    assert_eq!(
        load_state(&dir.path().join("no_such_folder")).expect("no folder"),
        None
    );

    let broken: [&[u8]; 9] = [
        b"",
        b"{",
        b"[]",
        b"null",
        b"\xff\xfe",
        br#"{"chat_id":5,"updated_at":"2026-12-01T04:00:13Z"}"#,
        br#"{"phase":"live","updated_at":"2026-12-01T04:00:13Z"}"#,
        br#"{"chat_id":5,"phase":"live","updated_at":"not a date"}"#,
        br#"{"chat_id":5,"phase":"live","updated_at":"2026-12-01T04:00:13Z","chunks":{"2026-11_001":{"records":1}}}"#,
    ];
    for text in broken {
        write_state(dir.path(), text);
        assert_eq!(
            load_state(dir.path()).expect("broken is not unreadable"),
            None,
            "{text:?}"
        );
    }
}

#[test]
fn a_state_json_that_is_a_folder_counts_as_missing() {
    let dir = tempfile::tempdir().expect("tempdir");
    fs::create_dir(dir.path().join("state.json")).expect("dir");
    assert_eq!(load_state(dir.path()).expect("not unreadable"), None);
}

#[cfg(windows)]
#[test]
fn an_unreadable_state_raises_state_unreadable_and_changes_nothing() {
    use std::os::windows::fs::OpenOptionsExt;

    let dir = tempfile::tempdir().expect("tempdir");
    write_state(dir.path(), &fixture("state_full"));
    let holder = fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(dir.path().join("state.json"))
        .expect("an exclusive handle");
    assert!(matches!(
        load_state(dir.path()),
        Err(ChatsError::StateUnreadable { .. })
    ));
    drop(holder);
    assert_eq!(
        fs::read(dir.path().join("state.json")).expect("read"),
        fixture("state_full")
    );
    assert_eq!(
        load_state(dir.path()).expect("readable again"),
        Some(state_full())
    );
}

#[cfg(unix)]
#[test]
fn an_unreadable_state_raises_state_unreadable_and_changes_nothing() {
    use std::os::unix::fs::PermissionsExt;

    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("state.json");
    write_state(dir.path(), &fixture("state_full"));
    fs::set_permissions(&path, fs::Permissions::from_mode(0o000)).expect("chmod");
    if fs::read(&path).is_ok() {
        return;
    }
    assert!(matches!(
        load_state(dir.path()),
        Err(ChatsError::StateUnreadable { .. })
    ));
    fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).expect("chmod back");
    assert_eq!(fs::read(&path).expect("read"), fixture("state_full"));
}

#[test]
fn later_picks_the_newer_moment_and_none_only_when_both_are_none() {
    use homedeck_chats::state::later;
    let (older, newer) = (
        Some(at("2026-01-01T00:00:00Z")),
        Some(at("2026-02-01T00:00:00Z")),
    );
    assert_eq!(later(older, newer), newer);
    assert_eq!(later(newer, older), newer);
    assert_eq!(later(None, older), older);
    assert_eq!(later(newer, None), newer);
    assert_eq!(later(None, None), None);
}

#[test]
fn total_records_sums_every_chunk() {
    assert_eq!(state_full().total_records(), 1205);
}

//! Part names and folder discovery. The table of names was checked against ChatImport's
//! `parse_part_name`.

use std::fs;
use std::path::{Path, PathBuf};

use homedeck_chats::layout::{
    MAX_PART_NUMBER, chat_folder_name, find_chat_folder, iter_chat_folders, journal_file_name,
    list_parts, parse_part_key, parse_part_name, part_file_name, part_key, staged_file_name,
};
use homedeck_chats::state::save_state;
use homedeck_chats::{ChatState, UtcSeconds};

fn names(paths: &[PathBuf]) -> Vec<String> {
    paths
        .iter()
        .map(|path| {
            path.file_name()
                .expect("a name")
                .to_string_lossy()
                .into_owned()
        })
        .collect()
}

fn state_for(chat_id: i64) -> ChatState {
    ChatState::new(chat_id, "t", None, UtcSeconds(1_800_000_000))
}

fn chat_folder(root: &Path, name: &str, state: Option<i64>) -> PathBuf {
    let folder = root.join(name);
    fs::create_dir_all(&folder).expect("folder");
    if let Some(chat_id) = state {
        save_state(&folder, &state_for(chat_id)).expect("state");
    }
    folder
}

#[test]
fn part_names_000_and_month_13_are_rejected() {
    let accepted = [
        ("2026-11_001.jsonl", ("2026-11", 1)),
        ("2026-12_999.jsonl", ("2026-12", 999)),
        ("0000-09_010.jsonl", ("0000-09", 10)),
        ("2026-10_100.jsonl", ("2026-10", 100)),
        ("2026-01_002.jsonl", ("2026-01", 2)),
    ];
    for (name, expected) in accepted {
        assert_eq!(parse_part_name(name), Some(expected), "{name}");
    }
    let rejected = [
        "2026-11_000.jsonl",
        "2026-13_001.jsonl",
        "2026-00_001.jsonl",
        "2026-01_1000.jsonl",
        "2026-1_001.jsonl",
        "2026-11_01.jsonl",
        "2026-11_001.jsonl.new",
        ".2026-11_001.jsonl",
        "2026-11_001.JSONL",
        "2026-11_001.jsonl\n",
        "2026-11-001.jsonl",
        "026-11_001.jsonl",
        "2026-11_001jsonl",
        "\u{662}026-11_001.jsonl",
        "2026-11_00\u{661}.jsonl",
        "2026-11_+01.jsonl",
        "state.json",
        "",
    ];
    for name in rejected {
        assert_eq!(parse_part_name(name), None, "{name:?}");
    }
}

#[test]
fn part_keys_are_part_names_without_the_extension() {
    assert_eq!(parse_part_key("2026-11_002"), Some(("2026-11", 2)));
    assert_eq!(parse_part_key("2026-11_002.jsonl"), None);
    assert_eq!(parse_part_key("../x"), None);
    assert_eq!(parse_part_key("2026-11_000"), None);
    assert_eq!(part_key("2026-11", 2), "2026-11_002");
    assert_eq!(part_file_name("2026-11", 2), "2026-11_002.jsonl");
    assert_eq!(
        part_file_name("2026-11", MAX_PART_NUMBER),
        "2026-11_999.jsonl"
    );
}

#[test]
fn service_file_names_follow_the_documented_layout() {
    assert_eq!(journal_file_name("2026-11"), ".2026-11.commit.json");
    assert_eq!(
        staged_file_name("2026-11_001.jsonl"),
        ".2026-11_001.jsonl.new"
    );
    assert_eq!(
        chat_folder_name("bancos_uruguay", -1_001_234_567_890),
        "bancos_uruguay_-1001234567890"
    );
}

#[test]
fn list_parts_returns_only_part_files_in_name_order() {
    let dir = tempfile::tempdir().expect("tempdir");
    for name in [
        "2026-11_002.jsonl",
        "2026-10_001.jsonl",
        "2026-11_001.jsonl",
        "2026-11_000.jsonl",
        "state.json",
        ".2026-11_001.jsonl.new",
        ".2026-11_001.jsonl.abc.tmp",
    ] {
        fs::write(dir.path().join(name), b"").expect("file");
    }
    fs::create_dir(dir.path().join("2026-12_001.jsonl")).expect("a folder named like a part");
    let parts = list_parts(dir.path()).expect("list");
    assert_eq!(
        names(&parts),
        [
            "2026-10_001.jsonl",
            "2026-11_001.jsonl",
            "2026-11_002.jsonl"
        ]
    );
}

#[test]
fn list_parts_of_a_missing_folder_is_empty() {
    let dir = tempfile::tempdir().expect("tempdir");
    assert!(
        list_parts(&dir.path().join("nope"))
            .expect("list")
            .is_empty()
    );
}

#[test]
fn names_beginning_with_an_underscore_are_never_chats() {
    let dir = tempfile::tempdir().expect("tempdir");
    chat_folder(dir.path(), "b_2", None);
    chat_folder(dir.path(), "a_1", None);
    chat_folder(dir.path(), "_exports", None);
    chat_folder(dir.path(), "_packs", None);
    fs::write(dir.path().join("_trim_log.jsonl"), b"").expect("file");
    fs::write(dir.path().join("loose_3"), b"").expect("a file is not a chat");
    let folders = iter_chat_folders(dir.path()).expect("list");
    assert_eq!(names(&folders), ["a_1", "b_2"]);
}

#[test]
fn find_chat_folder_prefers_the_state_over_the_name_suffix() {
    let dir = tempfile::tempdir().expect("tempdir");
    chat_folder(dir.path(), "a_77", None);
    chat_folder(dir.path(), "z_renamed_chat", Some(77));
    chat_folder(dir.path(), "m_77", Some(88));
    let found = find_chat_folder(dir.path(), 77)
        .expect("find")
        .expect("a folder");
    assert_eq!(
        found.file_name().and_then(|name| name.to_str()),
        Some("z_renamed_chat")
    );
}

#[test]
fn find_chat_folder_falls_back_to_the_first_suffix_match_without_a_usable_state() {
    let dir = tempfile::tempdir().expect("tempdir");
    chat_folder(dir.path(), "b_77", None);
    let broken = chat_folder(dir.path(), "a_77", None);
    fs::write(broken.join("state.json"), b"{broken").expect("write");
    chat_folder(dir.path(), "c_55", Some(55));
    chat_folder(dir.path(), "d_177", None);
    let found = find_chat_folder(dir.path(), 77)
        .expect("find")
        .expect("a folder");
    assert_eq!(
        found.file_name().and_then(|name| name.to_str()),
        Some("a_77")
    );
    assert_eq!(find_chat_folder(dir.path(), 99).expect("find"), None);
}

#[test]
fn find_chat_folder_in_a_missing_root_finds_nothing() {
    let dir = tempfile::tempdir().expect("tempdir");
    assert_eq!(
        find_chat_folder(&dir.path().join("nope"), 1).expect("find"),
        None
    );
}

#[cfg(unix)]
#[test]
fn a_link_to_a_folder_is_not_a_chat_folder_and_a_link_to_a_file_is_not_a_part() {
    let dir = tempfile::tempdir().expect("tempdir");
    let outside = tempfile::tempdir().expect("tempdir");
    std::os::unix::fs::symlink(outside.path(), dir.path().join("link_5")).expect("symlink");
    assert!(iter_chat_folders(dir.path()).expect("list").is_empty());

    let target = outside.path().join("data");
    fs::write(&target, b"").expect("file");
    std::os::unix::fs::symlink(&target, dir.path().join("2026-11_001.jsonl")).expect("symlink");
    assert!(list_parts(dir.path()).expect("list").is_empty());
}

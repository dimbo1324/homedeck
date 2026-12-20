use homedeck_chats::UtcSeconds;
use homedeck_chats::state::ChunkInfo;

use super::*;

fn state() -> ChatState {
    let mut state = ChatState::new(-1001, "Example", Some("example"), UtcSeconds(1_767_225_600));
    state.chunks.insert(
        "2026-11_001".to_string(),
        ChunkInfo {
            records: 10,
            first_id: 1,
            last_id: 9,
            bytes: 1000,
        },
    );
    state
}

#[test]
fn the_state_hash_is_stable_and_sees_names_and_chunks() {
    let base = state();
    assert_eq!(state_hash(&base), state_hash(&state()));
    let mut renamed = state();
    renamed.title = "Other".into();
    assert_ne!(state_hash(&base), state_hash(&renamed));
    let mut grown = state();
    grown.chunks.get_mut("2026-11_001").unwrap().bytes = 1001;
    assert_ne!(state_hash(&base), state_hash(&grown));
    let mut more = state();
    more.chunks
        .insert("2026-12_001".into(), ChunkInfo::default());
    assert_ne!(state_hash(&base), state_hash(&more));
}

#[test]
fn what_changes_on_every_save_does_not_change_the_hash() {
    let base = state();
    let mut saved = state();
    saved.updated_at = UtcSeconds(1_800_000_000);
    saved.last_recheck_at = Some(UtcSeconds(1_800_000_000));
    assert_eq!(state_hash(&base), state_hash(&saved));
}

#[test]
fn the_chunks_are_kept_as_json_for_the_database() {
    let json = chunks_json(&state());
    assert_eq!(json["2026-11_001"]["records"], 10);
    assert_eq!(json["2026-11_001"]["last_id"], 9);
    assert_eq!(json["2026-11_001"]["bytes"], 1000);
}

fn touch(dir: &Path, name: &str, content: &str) {
    std::fs::write(dir.join(name), content).unwrap();
}

#[test]
fn parts_are_listed_in_name_order_with_their_keys_and_sizes() {
    let dir = tempfile::tempdir().unwrap();
    touch(dir.path(), "2026-11_002.jsonl", "bb");
    touch(dir.path(), "2026-10_001.jsonl", "a");
    touch(dir.path(), "state.json", "{}");
    touch(dir.path(), "notes.txt", "x");
    touch(dir.path(), "2026-13_001.jsonl", "bad month");
    touch(dir.path(), ".2026-11_001.jsonl.new", "staged");
    let Listing::Ready(parts) = list_parts(dir.path()).unwrap() else {
        panic!("not ready");
    };
    let names: Vec<(&str, &str, u64)> = parts
        .iter()
        .map(|p| (p.name.as_str(), p.key.as_str(), p.size))
        .collect();
    assert_eq!(
        names,
        [
            ("2026-10_001.jsonl", "2026-10_001", 1),
            ("2026-11_002.jsonl", "2026-11_002", 2)
        ]
    );
}

#[test]
fn a_commit_journal_postpones_the_chat() {
    let dir = tempfile::tempdir().unwrap();
    touch(dir.path(), "2026-11_001.jsonl", "a");
    touch(dir.path(), ".2026-11.commit.json", "{}");
    assert!(matches!(
        list_parts(dir.path()).unwrap(),
        Listing::Rewriting
    ));
}

#[cfg(unix)]
#[test]
fn a_link_named_like_a_part_is_not_a_part() {
    let dir = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    touch(outside.path(), "real.jsonl", "secret");
    std::os::unix::fs::symlink(
        outside.path().join("real.jsonl"),
        dir.path().join("2026-11_001.jsonl"),
    )
    .unwrap();
    let Listing::Ready(parts) = list_parts(dir.path()).unwrap() else {
        panic!("not ready");
    };
    assert!(parts.is_empty());
}

#[test]
fn the_month_of_a_part_name() {
    assert_eq!(month_of("2026-11_001.jsonl"), Some("2026-11"));
    assert_eq!(month_of("state.json"), None);
}

#[test]
fn a_folder_with_a_state_is_scanned_and_one_without_is_left_out() {
    let root = tempfile::tempdir().unwrap();
    let chat = root.path().join("example_-1001");
    std::fs::create_dir(&chat).unwrap();
    std::fs::write(
        chat.join("state.json"),
        r#"{"v":1,"chat_id":-1001,"title":"Example","username":null,"phase":"live","last_id":0,"floor_id":0,"floor_reason":null,"last_recheck_at":null,"newest_date":null,"backfill":{"done":true,"head_id":0,"oldest_done_id":0,"started_at":null},"chunks":{},"updated_at":"2026-12-01T00:00:00Z"}"#,
    )
    .unwrap();
    std::fs::create_dir(root.path().join("empty_-5")).unwrap();
    std::fs::create_dir(root.path().join("_exports")).unwrap();
    let scanned = scan(root.path()).unwrap();
    assert_eq!(scanned.chats.len(), 1);
    assert_eq!(scanned.chats[0].folder_name, "example_-1001");
    assert_eq!(scanned.chats[0].state.chat_id, -1001);
    assert_eq!(
        scanned.chats[0].state_hash,
        state_hash(&scanned.chats[0].state)
    );
}

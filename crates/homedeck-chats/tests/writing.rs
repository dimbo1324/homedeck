mod support_folders;

use std::fs;

use homedeck_chats::fileio::FailingFs;
use homedeck_chats::recover::recover_chat;
use homedeck_chats::writer::ChunkWriter;
use homedeck_chats::{ChatsError, Record};
use support_folders::*;

fn old_month(folder: &std::path::Path, ids: std::ops::RangeInclusive<i64>, max: u64) {
    let writer = ChunkWriter::new(folder, max, clock());
    let messages: Vec<_> = ids.map(|id| message(id, "2026-11-05")).collect();
    writer
        .write_month(&new_state(), "2026-11", &messages)
        .expect("seed");
}

fn crash_loop(grow: bool, merge: bool, crash: bool) {
    for step in 1..200 {
        let dir = tempfile::tempdir().expect("tempdir");
        let folder = dir.path().join("chat");
        let (seed, fresh): (std::ops::RangeInclusive<i64>, std::ops::RangeInclusive<i64>) = if grow
        {
            (1..=3, 4..=14)
        } else {
            (1..=14, 100..=100)
        };
        old_month(&folder, seed, 400);
        let before = month_lines(&folder, "2026-11");
        let state = homedeck_chats::state::load_state(&folder)
            .expect("load")
            .expect("state");
        let messages: Vec<_> = fresh.map(|id| message(id, "2026-11-06")).collect();
        let fs = if crash {
            FailingFs::crash_at(step)
        } else {
            FailingFs::fail_once_at(step)
        };
        let max = if grow { 400 } else { 100_000 };
        let writer = ChunkWriter::with_fs(&folder, max, clock(), &fs);
        let outcome = if merge {
            writer.merge_month(&state, "2026-11", &messages)
        } else if grow {
            writer.write_month(&state, "2026-11", &messages)
        } else {
            let kept: Vec<_> = (1..=3).map(|id| message(id, "2026-11-05")).collect();
            writer.write_month(&state, "2026-11", &kept)
        };
        recover_chat(&folder, NOW, Some(CHAT), None).expect("recover");
        let after = month_lines(&folder, "2026-11");
        assert!(
            leftovers(&folder).is_empty(),
            "step {step}: {:?}",
            leftovers(&folder)
        );
        let mut unique = after.clone();
        unique.sort();
        unique.dedup();
        assert_eq!(unique.len(), after.len(), "step {step}: duplicated line");
        if outcome.is_ok() {
            assert!(after != before || merge && !grow);
            return;
        }
        let new_lines = if merge {
            let mut all = before.clone();
            all.extend(
                (if grow { 4..=14 } else { 100..=100 }).map(|id| line(&message(id, "2026-11-06"))),
            );
            all.sort();
            all
        } else if grow {
            (4..=14)
                .map(|id| line(&message(id, "2026-11-06")))
                .collect()
        } else {
            (1..=3).map(|id| line(&message(id, "2026-11-05"))).collect()
        };
        let mut sorted_after = after.clone();
        sorted_after.sort();
        let mut sorted_before = before.clone();
        sorted_before.sort();
        let mut sorted_new = new_lines;
        sorted_new.sort();
        assert!(
            sorted_after == sorted_before || sorted_after == sorted_new,
            "step {step}: the month is neither the old nor the new one"
        );
    }
    panic!("the operation never succeeded");
}

#[test]
fn every_failing_step_of_write_month_growing_leaves_a_whole_month() {
    crash_loop(true, false, false);
    crash_loop(true, false, true);
}

#[test]
fn every_failing_step_of_write_month_shrinking_leaves_a_whole_month() {
    crash_loop(false, false, false);
    crash_loop(false, false, true);
}

#[test]
fn every_failing_step_of_merge_month_leaves_a_whole_month() {
    crash_loop(true, true, false);
    crash_loop(true, true, true);
    crash_loop(false, true, false);
    crash_loop(false, true, true);
}

#[test]
fn an_unknown_kind_is_kept_as_opaque_bytes_through_a_month_merge() {
    let dir = tempfile::tempdir().expect("tempdir");
    let folder = dir.path().join("chat");
    fs::create_dir_all(&folder).expect("dir");
    let unknown = br#"{"v":2,"kind":"reaction","z":1,"a":{"y":1,"b":2}}"#;
    let mut file = line(&message(1, "2026-11-05"));
    file.extend_from_slice(unknown);
    file.push(b'\n');
    fs::write(folder.join("2026-11_001.jsonl"), &file).expect("write");
    let writer = ChunkWriter::new(&folder, 100_000, clock());
    writer
        .merge_month(&new_state(), "2026-11", &[message(2, "2026-11-06")])
        .expect("merge");
    let lines = month_lines(&folder, "2026-11");
    assert_eq!(lines.len(), 3);
    assert!(lines.contains(&[unknown.as_slice(), b"\n"].concat()));
}

#[test]
fn append_rolls_over_to_the_next_part_at_the_size_limit() {
    let dir = tempfile::tempdir().expect("tempdir");
    let folder = dir.path().join("chat");
    let writer = ChunkWriter::new(&folder, 300, clock());
    let mut state = new_state();
    for id in 1..=3 {
        state = writer
            .append(&state, &[Record::Message(message(id, "2026-11-05"))])
            .expect("append");
    }
    assert!(state.chunks.contains_key("2026-11_001"));
    assert!(state.chunks.contains_key("2026-11_002"));
    assert_eq!(state.last_id, 3);
}

#[test]
fn append_refuses_when_state_lists_a_part_that_was_deleted_by_hand() {
    let dir = tempfile::tempdir().expect("tempdir");
    let folder = dir.path().join("chat");
    let writer = ChunkWriter::new(&folder, 100_000, clock());
    let state = writer
        .append(&new_state(), &[Record::Message(message(1, "2026-10-05"))])
        .expect("append");
    let state = writer
        .append(&state, &[Record::Message(message(2, "2026-11-05"))])
        .expect("append");
    fs::remove_file(folder.join("2026-11_001.jsonl")).expect("remove");
    let october = fs::read(folder.join("2026-10_001.jsonl")).expect("read");
    let batch = [
        Record::Message(message(3, "2026-10-06")),
        Record::Message(message(4, "2026-11-06")),
    ];
    let outcome = writer.append(&state, &batch);
    assert!(matches!(outcome, Err(ChatsError::PartMissing { .. })));
    assert_eq!(
        fs::read(folder.join("2026-10_001.jsonl")).expect("read"),
        october
    );
}

#[test]
fn append_saves_state_only_after_the_data_is_synced() {
    let dir = tempfile::tempdir().expect("tempdir");
    let folder = dir.path().join("chat");
    let state = new_state();
    let first = FailingFs::fail_once_at(1);
    let writer = ChunkWriter::with_fs(&folder, 100_000, clock(), &first);
    assert!(
        writer
            .append(&state, &[Record::Message(message(1, "2026-11-05"))])
            .is_err()
    );
    assert!(!folder.join("state.json").exists());
    assert!(!folder.join("2026-11_001.jsonl").exists());
}

#[test]
fn write_month_keeps_the_first_occurrence_of_a_duplicate_id() {
    let dir = tempfile::tempdir().expect("tempdir");
    let folder = dir.path().join("chat");
    let writer = ChunkWriter::new(&folder, 100_000, clock());
    let mut first = message(5, "2026-11-05");
    first.text = "first".to_string();
    let mut second = message(5, "2026-11-05");
    second.text = "second".to_string();
    writer
        .write_month(&new_state(), "2026-11", &[first.clone(), second])
        .expect("write");
    assert_eq!(month_lines(&folder, "2026-11"), vec![line(&first)]);
}

#[test]
fn a_month_over_999_parts_is_an_error() {
    let dir = tempfile::tempdir().expect("tempdir");
    let folder = dir.path().join("chat");
    let writer = ChunkWriter::new(&folder, 1, clock());
    let messages: Vec<_> = (1..=1000).map(|id| message(id, "2026-11-05")).collect();
    let outcome = writer.write_month(&new_state(), "2026-11", &messages);
    assert!(matches!(outcome, Err(ChatsError::TooManyParts { .. })));
    assert!(!folder.exists());
}

#[test]
fn merge_month_keeps_an_unparsable_line_after_its_predecessor() {
    let dir = tempfile::tempdir().expect("tempdir");
    let folder = dir.path().join("chat");
    fs::create_dir_all(&folder).expect("dir");
    let mut file = line(&message(1, "2026-11-05"));
    file.extend_from_slice(b"junk\n");
    file.extend(line(&message(9, "2026-11-05")));
    fs::write(folder.join("2026-11_001.jsonl"), file).expect("write");
    let writer = ChunkWriter::new(&folder, 100_000, clock());
    writer
        .merge_month(&new_state(), "2026-11", &[message(5, "2026-11-06")])
        .expect("merge");
    let lines = month_lines(&folder, "2026-11");
    assert_eq!(lines[1], b"junk\n");
    assert_eq!(lines.len(), 4);
}

#[test]
fn recover_cuts_a_truncated_last_line() {
    let dir = tempfile::tempdir().expect("tempdir");
    let folder = dir.path().join("chat");
    fs::create_dir_all(&folder).expect("dir");
    let mut file = line(&message(1, "2026-11-05"));
    file.extend_from_slice(b"{\"v\":1,\"kind\":\"mess");
    fs::write(folder.join("2026-11_001.jsonl"), &file).expect("write");
    let state = recover_chat(&folder, NOW, Some(CHAT), Some("T")).expect("recover");
    assert_eq!(
        fs::read(folder.join("2026-11_001.jsonl")).expect("read"),
        line(&message(1, "2026-11-05"))
    );
    assert_eq!(state.chunks["2026-11_001"].records, 1);
    assert_eq!(state.chat_id, CHAT);
}

#[test]
fn recover_adds_a_newline_to_a_valid_last_line_without_one() {
    let dir = tempfile::tempdir().expect("tempdir");
    let folder = dir.path().join("chat");
    fs::create_dir_all(&folder).expect("dir");
    let mut file = line(&message(1, "2026-11-05"));
    file.pop();
    fs::write(folder.join("2026-11_001.jsonl"), &file).expect("write");
    recover_chat(&folder, NOW, Some(CHAT), None).expect("recover");
    assert_eq!(
        fs::read(folder.join("2026-11_001.jsonl")).expect("read"),
        line(&message(1, "2026-11-05"))
    );
}

#[test]
fn recover_raises_the_floor_when_parts_were_deleted_by_hand() {
    let dir = tempfile::tempdir().expect("tempdir");
    let folder = dir.path().join("chat");
    let writer = ChunkWriter::new(&folder, 100_000, clock());
    let state = writer
        .write_month(&new_state(), "2026-10", &[message(1, "2026-10-05")])
        .expect("w");
    writer
        .write_month(&state, "2026-11", &[message(7, "2026-11-05")])
        .expect("w");
    fs::remove_file(folder.join("2026-10_001.jsonl")).expect("remove");
    let recovered = recover_chat(&folder, NOW, Some(CHAT), None).expect("recover");
    assert_eq!(recovered.floor_id, 7);
    assert_eq!(recovered.floor_reason.as_deref(), Some("manual_delete"));
    assert_eq!(recovered.chunks.len(), 1);
}

#[test]
fn recover_rebuilds_a_missing_state_from_the_first_message() {
    let dir = tempfile::tempdir().expect("tempdir");
    let folder = dir.path().join("chat");
    old_month(&folder, 3..=5, 100_000);
    fs::remove_file(folder.join("state.json")).expect("remove");
    let state = recover_chat(&folder, NOW, None, None).expect("recover");
    assert_eq!(
        (state.chat_id, state.phase.as_str(), state.floor_id),
        (CHAT, "recover", 3)
    );
    assert_eq!(state.last_id, 5);
}

#[test]
fn recover_removes_stale_temporary_files() {
    let dir = tempfile::tempdir().expect("tempdir");
    let folder = dir.path().join("chat");
    old_month(&folder, 1..=2, 100_000);
    fs::write(folder.join(".state.json.abc.tmp"), b"x").expect("write");
    fs::write(folder.join("notes.tmp"), b"x").expect("write");
    recover_chat(&folder, NOW, Some(CHAT), None).expect("recover");
    assert!(!folder.join(".state.json.abc.tmp").exists());
    assert!(folder.join("notes.tmp").exists());
}

#[test]
fn recover_trusts_a_part_whose_size_matches_without_reading_it() {
    let dir = tempfile::tempdir().expect("tempdir");
    let folder = dir.path().join("chat");
    old_month(&folder, 1..=2, 100_000);
    let mut state = homedeck_chats::state::load_state(&folder)
        .expect("load")
        .expect("state");
    state.chunks.get_mut("2026-11_001").expect("chunk").records = 99;
    homedeck_chats::state::save_state(&folder, &state).expect("save");
    let state = recover_chat(&folder, NOW, Some(CHAT), None).expect("recover");
    assert_eq!(state.chunks["2026-11_001"].records, 99);
}

#[test]
fn staged_files_without_a_journal_are_removed_by_recovery() {
    let dir = tempfile::tempdir().expect("tempdir");
    let folder = dir.path().join("chat");
    old_month(&folder, 1..=2, 100_000);
    fs::write(folder.join(".2026-11_001.jsonl.new"), b"{}\n").expect("write");
    recover_chat(&folder, NOW, Some(CHAT), None).expect("recover");
    assert!(leftovers(&folder).is_empty());
    assert_eq!(month_lines(&folder, "2026-11").len(), 2);
}

#[test]
fn recover_never_rewrites_a_whole_part() {
    let dir = tempfile::tempdir().expect("tempdir");
    let folder = dir.path().join("chat");
    fs::create_dir_all(&folder).expect("dir");
    let mut file = line(&message(1, "2026-11-05"));
    file.extend_from_slice(b"{\"cut\":");
    fs::write(folder.join("2026-11_001.jsonl"), &file).expect("write");
    let crashing = FailingFs::crash_at(2);
    let outcome =
        homedeck_chats::recover::recover_chat_with(&crashing, &folder, NOW, Some(CHAT), None);
    assert!(outcome.is_err());
    assert!(crashing.calls() >= 2);
    let kept = fs::read(folder.join("2026-11_001.jsonl")).expect("read");
    assert!(kept.starts_with(&line(&message(1, "2026-11-05"))));
}

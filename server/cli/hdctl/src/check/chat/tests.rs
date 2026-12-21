use homedeck_chats::layout::chat_folder_name;
use homedeck_chats::state::scan_chat_folders;
use homedeck_chats::textnorm::slugify;
use homedeck_chats::time::UtcSeconds;
use pretty_assertions::assert_eq;
use server_common::selfcheck::{CHAT_ID, MESSAGES, SLUG, TITLE, folder_name};

use super::{LINES, PROBES, Removal, Written, is_invented_message, remove, write};

fn now() -> UtcSeconds {
    UtcSeconds::parse("2026-12-21T20:00:00Z").expect("a date")
}

fn folder_of(root: &std::path::Path) -> std::path::PathBuf {
    root.join(folder_name())
}

#[test]
fn the_slug_and_the_folder_agree_with_the_servers_constants() {
    assert_eq!(slugify(TITLE), SLUG);
    assert_eq!(chat_folder_name(SLUG, CHAT_ID), folder_name());
}

#[test]
fn the_chat_has_the_message_count_the_server_knows() {
    assert_eq!(i64::try_from(LINES.len()).expect("a count"), MESSAGES);
    let ids: Vec<i64> = LINES.iter().map(|line| line.id).collect();
    assert_eq!(ids, (1..=MESSAGES).collect::<Vec<i64>>());
    assert!(is_invented_message(1) && is_invented_message(8));
    assert!(!is_invented_message(0) && !is_invented_message(9));
}

#[test]
fn every_date_parses_and_lies_far_outside_any_report_window() {
    let two_years = 2 * 365 * 86_400;
    for line in &LINES {
        let date = UtcSeconds::parse(line.at).expect(line.at);
        assert!(date.0 < now().0 - two_years, "{}", line.at);
    }
}

#[test]
fn replies_point_at_earlier_messages_of_the_chat() {
    for line in &LINES {
        if let Some(parent) = line.reply_to {
            assert!(
                parent < line.id && is_invented_message(parent),
                "{}",
                line.id
            );
        }
    }
}

#[test]
fn each_probe_names_words_of_the_message_it_expects() {
    assert_eq!(PROBES.len(), 3);
    for probe in &PROBES {
        let first = probe.expected[0];
        let line = LINES.iter().find(|line| line.id == first).expect("a line");
        assert!(
            line.text.to_lowercase().contains(probe.query),
            "{}: {}",
            probe.language,
            line.text
        );
        assert!(probe.expected.iter().all(|id| is_invented_message(*id)));
    }
}

#[test]
fn the_written_chat_reads_back_as_an_archive_chat_with_its_reserved_identity() {
    let root = tempfile::tempdir().expect("a directory");
    let written = write(root.path(), now()).expect("written");
    assert_eq!(
        written,
        Written {
            messages: 8,
            parts: 2
        }
    );
    let found = scan_chat_folders(root.path()).expect("a scan");
    assert_eq!(found.chats.len(), 1);
    assert!(found.unreadable.is_empty());
    let chat = &found.chats[0];
    assert_eq!(chat.state.chat_id, CHAT_ID);
    assert_eq!(chat.state.title, TITLE);
    assert_eq!(chat.state.username, None);
    assert_eq!(chat.state.phase, "live");
    assert_eq!(chat.state.last_id, 8);
    assert_eq!(
        chat.state
            .chunks
            .keys()
            .map(String::as_str)
            .collect::<Vec<_>>(),
        ["2001-02_001", "2001-03_001"]
    );
    assert_eq!(chat.state.total_records(), 8);
    assert_eq!(chat.folder, folder_of(root.path()));
}

#[test]
fn the_part_files_hold_one_json_line_per_message_with_the_original_text() {
    let root = tempfile::tempdir().expect("a directory");
    write(root.path(), now()).expect("written");
    let part =
        std::fs::read_to_string(folder_of(root.path()).join("2001-02_001.jsonl")).expect("a part");
    assert_eq!(part.lines().count(), 4);
    assert!(part.contains("комиссия за перевод"));
    assert!(part.contains("-9000000000000001"));
}

#[test]
fn writing_without_an_archive_folder_is_an_error() {
    let root = tempfile::tempdir().expect("a directory");
    assert!(write(&root.path().join("missing"), now()).is_err());
}

#[test]
fn removing_takes_the_chat_folder_and_nothing_beside_it() {
    let root = tempfile::tempdir().expect("a directory");
    let other = root.path().join("bancos_-1001234567890");
    std::fs::create_dir_all(&other).expect("another chat");
    std::fs::write(other.join("state.json"), "{}").expect("a file");
    write(root.path(), now()).expect("written");
    assert_eq!(remove(root.path()).expect("removed"), Removal::Removed);
    assert!(!folder_of(root.path()).exists());
    assert!(other.join("state.json").is_file());
}

#[test]
fn removing_what_is_not_there_is_not_an_error() {
    let root = tempfile::tempdir().expect("a directory");
    assert_eq!(remove(root.path()).expect("nothing"), Removal::Absent);
    assert_eq!(
        remove(&root.path().join("missing")).expect("nothing"),
        Removal::Absent
    );
}

#[test]
fn a_folder_with_a_subfolder_is_left_alone() {
    let root = tempfile::tempdir().expect("a directory");
    std::fs::create_dir_all(folder_of(root.path()).join("media")).expect("a subfolder");
    assert!(remove(root.path()).is_err());
    assert!(folder_of(root.path()).join("media").is_dir());
}

#[test]
fn a_plain_file_in_the_folders_place_is_left_alone() {
    let root = tempfile::tempdir().expect("a directory");
    std::fs::write(folder_of(root.path()), "not a folder").expect("a file");
    assert!(remove(root.path()).is_err());
    assert!(folder_of(root.path()).is_file());
}

#[cfg(unix)]
#[test]
fn a_link_in_the_folders_place_is_never_followed() {
    let root = tempfile::tempdir().expect("a directory");
    let target = tempfile::tempdir().expect("a target");
    std::fs::write(target.path().join("keep.txt"), "x").expect("a file");
    std::os::unix::fs::symlink(target.path(), folder_of(root.path())).expect("a link");
    assert!(remove(root.path()).is_err());
    assert!(target.path().join("keep.txt").is_file());
}

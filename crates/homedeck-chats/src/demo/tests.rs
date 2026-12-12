use std::collections::BTreeSet;
use std::fs;

use super::*;
use crate::integrity::{Severity, check};
use crate::layout::{iter_chat_folders, list_parts};
use crate::reader::iter_records;
use crate::state::load_state;

const NOW: UtcSeconds = UtcSeconds(1_796_100_000);

fn archive(now: UtcSeconds) -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().expect("tempdir");
    let root = dir.path().join("demo-archive");
    write_demo_archive(&root, now).expect("write");
    (dir, root)
}

fn records_of(root: &Path) -> Vec<Record> {
    let mut all = Vec::new();
    for folder in iter_chat_folders(root).expect("folders") {
        let parts = list_parts(&folder).expect("parts");
        all.extend(iter_records(&parts).map(|record| record.expect("record")));
    }
    all
}

#[test]
fn the_phrases_file_is_ascii_and_has_three_complete_chats() {
    assert!(include_str!("phrases.txt").is_ascii());
    let scripts = scripts();
    assert_eq!(scripts.len(), 3);
    let ids: BTreeSet<_> = scripts.iter().map(|script| script.chat_id).collect();
    assert_eq!(ids.len(), 3);
    for script in scripts {
        assert!(script.chat_id < 0 && !script.title.is_empty());
        assert!(script.senders.len() >= 3);
        for list in [
            &script.plain,
            &script.links,
            &script.replies,
            &script.captions,
        ] {
            assert!(list.len() >= 3, "{}", script.title);
        }
        assert!(script.edits.len() >= 3 && script.deleted.len() >= 2);
        assert!(
            script
                .links
                .iter()
                .all(|text| text.contains("https://example.org/"))
        );
    }
}

#[test]
fn the_texts_are_in_english_spanish_and_russian() {
    let all: String = scripts()
        .iter()
        .flat_map(|script| script.plain.iter())
        .cloned()
        .collect();
    assert!(all.contains("trail"));
    assert!(all.contains('\u{e1}') || all.contains('\u{f1}'));
    assert!(
        all.chars()
            .any(|letter| ('\u{430}'..='\u{44f}').contains(&letter))
    );
}

#[test]
fn the_archive_has_a_few_hundred_records_and_passes_the_integrity_check() {
    let (_dir, root) = archive(NOW);
    let records = records_of(&root);
    assert!((300..=600).contains(&records.len()), "{}", records.len());
    assert_eq!(iter_chat_folders(&root).expect("folders").len(), 3);
    let issues = check(&root).expect("check");
    assert!(
        issues.iter().all(|issue| issue.severity != Severity::Error),
        "{issues:?}"
    );
    for folder in iter_chat_folders(&root).expect("folders") {
        let state = load_state(&folder).expect("state").expect("present");
        assert_eq!(state.phase, "live");
        assert!(state.backfill.done);
        assert!(state.total_records() > 100);
    }
}

#[test]
fn it_has_replies_edits_a_deletion_links_and_media_marks_without_files() {
    let (_dir, root) = archive(NOW);
    let records = records_of(&root);
    let messages: Vec<&MessageRecord> = records
        .iter()
        .filter_map(|record| match record {
            Record::Message(message) => Some(message),
            _ => None,
        })
        .collect();
    assert!(
        messages
            .iter()
            .any(|message| message.reply_to_msg_id.is_some())
    );
    assert!(
        messages
            .iter()
            .any(|message| message.text.contains("https://example.org/"))
    );
    assert!(
        records
            .iter()
            .any(|record| matches!(record, Record::Edit(_)))
    );
    assert!(
        records
            .iter()
            .any(|record| matches!(record, Record::Delete(_)))
    );
    let with_media: Vec<_> = messages
        .iter()
        .filter_map(|message| message.media.as_ref())
        .collect();
    assert!(!with_media.is_empty());
    assert!(with_media.iter().all(|media| media.file.is_none()));
    for folder in iter_chat_folders(&root).expect("folders") {
        assert!(!folder.join("media").exists(), "no real media files");
    }
}

#[test]
fn every_chat_has_messages_in_each_of_the_last_three_weeks_and_goes_back_months() {
    let (_dir, root) = archive(NOW);
    let records = records_of(&root);
    for script in scripts() {
        let dates: Vec<i64> = records
            .iter()
            .filter_map(|record| match record {
                Record::Message(message) if message.chat_id == script.chat_id => {
                    Some(message.date.0)
                }
                _ => None,
            })
            .collect();
        for week in 0..3 {
            let (from, to) = (NOW.0 - (week + 1) * 7 * DAY, NOW.0 - week * 7 * DAY);
            assert!(
                dates.iter().any(|date| (from..to).contains(date)),
                "{} week {week}",
                script.title
            );
        }
        assert!(dates.iter().all(|date| *date < NOW.0));
        assert!(
            dates
                .iter()
                .min()
                .is_some_and(|oldest| NOW.0 - oldest > 90 * DAY)
        );
    }
}

#[test]
fn the_same_moment_gives_the_same_bytes_and_another_moment_other_dates() {
    let (_first_dir, first) = archive(NOW);
    let (_second_dir, second) = archive(NOW);
    for folder in iter_chat_folders(&first).expect("folders") {
        let name = folder.file_name().expect("name");
        for part in list_parts(&folder).expect("parts") {
            let other = second.join(name).join(part.file_name().expect("file"));
            assert_eq!(fs::read(&part).expect("a"), fs::read(&other).expect("b"));
        }
    }
    let (_later_dir, later) = archive(UtcSeconds(NOW.0 + 5 * DAY));
    let newest = |root: &Path| {
        records_of(root)
            .iter()
            .filter_map(|record| match record {
                Record::Message(message) => Some(message.date.0),
                _ => None,
            })
            .max()
    };
    assert!(newest(&later) > newest(&first));
}

#[test]
fn nothing_in_it_looks_like_a_real_phone_number_or_account() {
    let (_dir, root) = archive(NOW);
    for record in records_of(&root) {
        let Record::Message(message) = record else {
            continue;
        };
        assert!(message.sender_username.is_none());
        assert!(message.sender_id.is_some_and(|id| id >= FIRST_SENDER_ID));
        let digits = message.text.chars().filter(char::is_ascii_digit).count();
        assert!(digits < 7, "{}", message.text);
        assert!(!message.text.contains('@'));
    }
}

#[test]
fn a_fresh_archive_is_kept_and_a_stale_one_is_made_again() {
    let (_dir, root) = archive(NOW);
    assert!(is_current(&root, UtcSeconds(NOW.0 + 3600)));
    assert!(!ensure_demo_archive(&root, UtcSeconds(NOW.0 + 3600)).expect("ensure"));
    let later = UtcSeconds(NOW.0 + STALE_AFTER_SECS + 1);
    assert!(!is_current(&root, later));
    assert!(ensure_demo_archive(&root, later).expect("ensure"));
    assert!(is_current(&root, later));
    assert_eq!(iter_chat_folders(&root).expect("folders").len(), 3);
}

#[test]
fn a_folder_that_is_not_a_demo_archive_is_refused_and_left_alone() {
    let dir = tempfile::tempdir().expect("tempdir");
    let root = dir.path().join("mine");
    fs::create_dir_all(&root).expect("create");
    fs::write(root.join("notes.txt"), "keep me").expect("write");
    assert!(matches!(
        write_demo_archive(&root, NOW),
        Err(ChatsError::InvalidRoot(_))
    ));
    assert_eq!(
        fs::read_to_string(root.join("notes.txt")).expect("read"),
        "keep me"
    );
}

#[test]
fn an_empty_folder_and_one_held_by_another_writer_are_handled() {
    let dir = tempfile::tempdir().expect("tempdir");
    let root = dir.path().join("empty");
    fs::create_dir_all(&root).expect("create");
    assert!(write_demo_archive(&root, NOW).is_ok());
    let held = ArchiveLock::acquire(&root).expect("lock");
    assert!(matches!(
        write_demo_archive(&root, NOW),
        Err(ChatsError::Locked { .. })
    ));
    drop(held);
}

#[cfg(windows)]
#[test]
fn a_clearing_that_was_cut_short_is_finished_by_the_next_one() {
    use std::os::windows::fs::OpenOptionsExt;

    let (_dir, root) = archive(NOW);
    let state = iter_chat_folders(&root).expect("folders")[0].join("state.json");
    let held = fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(state)
        .expect("held");
    let later = UtcSeconds(NOW.0 + STALE_AFTER_SECS + 1);
    assert!(write_demo_archive(&root, later).is_err());
    drop(held);
    assert!(ensure_demo_archive(&root, later).expect("made again"));
    assert_eq!(iter_chat_folders(&root).expect("folders").len(), 3);
}

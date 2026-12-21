use pretty_assertions::assert_eq;
use server_common::storage::ArchiveState;

use super::*;
use crate::storage::fixtures::Disks;

fn all() -> BTreeSet<Kind> {
    Kind::ALL.into_iter().collect()
}

#[test]
fn no_kind_named_means_all_three_and_a_bad_word_is_refused() {
    assert_eq!(parse_kinds(&[]).unwrap(), all());
    assert_eq!(
        parse_kinds(&["backups".to_string()]).unwrap(),
        BTreeSet::from([Kind::Backups])
    );
    assert!(matches!(
        parse_kinds(&["database".to_string()]),
        Err(StorageApiError::BadKind(word)) if word == "database"
    ));
}

#[test]
fn a_part_that_is_online_and_ours_can_take_everything() {
    let disks = Disks::new();
    disks.open_part(2, "inst", ArchiveState::Empty);
    let storage = disks.storage(&[(2, true)], &[]);
    assert_eq!(check(&storage, 2, &all()).unwrap(), all());
}

#[test]
fn what_is_written_there_already_is_left_out_and_nothing_left_is_refused() {
    let disks = Disks::new();
    disks.open_part(2, "inst", ArchiveState::Copied);
    let storage = disks.storage(&[(2, true)], &[(Kind::Backups, 2)]);
    let moving = check(&storage, 2, &all()).unwrap();
    assert_eq!(moving, BTreeSet::from([Kind::Archive, Kind::Exports]));
    assert!(matches!(
        check(&storage, 2, &BTreeSet::from([Kind::Backups])),
        Err(StorageApiError::AlreadyActive(2))
    ));
}

#[test]
fn a_part_that_is_unknown_detached_missing_or_foreign_is_refused() {
    let disks = Disks::new();
    disks.open_part(2, "inst", ArchiveState::Empty);
    disks.open_part(3, "someone-else", ArchiveState::Empty);
    let storage = disks.storage(&[(2, false), (3, true), (4, true)], &[]);
    assert!(matches!(
        check(&storage, 9, &all()),
        Err(StorageApiError::UnknownPart(9))
    ));
    assert!(matches!(
        check(&storage, 2, &all()),
        Err(StorageApiError::Offline(2))
    ));
    assert!(matches!(
        check(&storage, 3, &all()),
        Err(StorageApiError::ForeignPart(3))
    ));
    assert!(matches!(
        check(&storage, 4, &all()),
        Err(StorageApiError::Offline(4))
    ));
}

#[test]
fn a_part_with_messages_of_its_own_takes_backups_but_not_the_archive() {
    let disks = Disks::new();
    disks.open_part(2, "inst", ArchiveState::Live);
    let storage = disks.storage(&[(2, true)], &[]);
    assert!(matches!(
        check(&storage, 2, &all()),
        Err(StorageApiError::InUse(2))
    ));
    let backups = BTreeSet::from([Kind::Backups, Kind::Exports]);
    assert_eq!(check(&storage, 2, &backups).unwrap(), backups);
}

#[test]
fn the_consequences_follow_the_kinds_and_are_fixed_codes() {
    let archive = consequences(&BTreeSet::from([Kind::Archive]));
    assert!(archive.contains(&"collection_pauses_for_a_minute".to_string()));
    assert!(archive.contains(&"nothing_already_written_is_moved".to_string()));
    let exports = consequences(&BTreeSet::from([Kind::Exports]));
    assert!(!exports.contains(&"collection_pauses_for_a_minute".to_string()));
    assert!(exports.contains(&"new_exports_go_to_the_new_part".to_string()));
}

#[test]
fn every_refusal_has_a_fixed_reason_word() {
    assert_eq!(reason_of(&StorageApiError::Offline(2)), "part_offline");
    assert_eq!(reason_of(&StorageApiError::InUse(2)), "part_in_use");
    assert_eq!(reason_of(&StorageApiError::Busy), "switch_failed");
}

fn step(outcome: &str) -> StorageSwitchStep {
    StorageSwitchStep {
        kind: "archive".into(),
        outcome: outcome.into(),
        reason: None,
        chats: 0,
        files: 0,
        bytes: 0,
    }
}

#[test]
fn the_outcome_counts_only_what_was_done() {
    assert_eq!(outcome_of(&[step("ok"), step("ok")]), "ok");
    assert_eq!(outcome_of(&[step("ok"), step("failed")]), "partial");
    assert_eq!(outcome_of(&[step("failed"), step("not_run")]), "failed");
    assert_eq!(outcome_of(&[step("failed"), step("failed")]), "failed");
}

#[test]
fn a_step_that_was_not_tried_says_why() {
    let skipped = not_run(Kind::Backups);
    assert_eq!(skipped.outcome, "not_run");
    assert_eq!(skipped.reason.as_deref(), Some("archive_may_still_finish"));
    assert_eq!(skipped.kind, "backups");
}

use std::collections::HashMap;

use pretty_assertions::assert_eq;
use server_common::storage::{ArchiveState, Kind};

use super::*;
use crate::storage::fixtures::{Disks, at};

fn known(rows: &[Row]) -> HashMap<u32, Row> {
    rows.iter().cloned().map(|row| (row.number, row)).collect()
}

#[test]
fn the_first_look_records_every_part_without_announcing_anything() {
    let disks = Disks::new();
    disks.open_part(2, "inst", ArchiveState::Live);
    let storage = disks.storage(&[(2, true)], &[(Kind::Archive, 2)]);
    let (rows, changes) = rows_from(&storage, &HashMap::new(), at("2026-12-21T12:00:00Z"));
    assert_eq!(changes, Changes::default());
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[1].active_for, ["archive"]);
    assert!(
        rows.iter()
            .all(|row| row.online && row.offline_since.is_none())
    );
}

#[test]
fn a_part_that_was_online_and_is_not_is_announced_once_with_its_moment() {
    let disks = Disks::new();
    disks.open_part(2, "inst", ArchiveState::Live);
    let storage = disks.storage(&[(2, true)], &[]);
    let (before, _) = rows_from(&storage, &HashMap::new(), at("2026-12-21T12:00:00Z"));
    std::fs::remove_file(disks.dir.path().join("parts/2/part.json")).unwrap();
    let moment = at("2026-12-22T01:00:00Z");
    let (after, changes) = rows_from(&storage, &known(&before), moment);
    assert_eq!(changes.went_offline, [2]);
    assert_eq!(after[1].offline_since, Some(moment));
    let (again, changes) = rows_from(&storage, &known(&after), at("2026-12-22T02:00:00Z"));
    assert_eq!(changes, Changes::default());
    assert_eq!(
        again[1].offline_since,
        Some(moment),
        "the moment it left is kept"
    );
}

#[test]
fn a_part_that_comes_back_is_announced_and_forgets_its_absence() {
    let disks = Disks::new();
    disks.open_part(2, "inst", ArchiveState::Live);
    let storage = disks.storage(&[(2, true)], &[]);
    let (before, _) = rows_from(&storage, &HashMap::new(), at("2026-12-21T12:00:00Z"));
    let marker = disks.dir.path().join("parts/2/part.json");
    let kept = std::fs::read(&marker).unwrap();
    std::fs::remove_file(&marker).unwrap();
    let (gone, _) = rows_from(&storage, &known(&before), at("2026-12-22T01:00:00Z"));
    std::fs::write(&marker, kept).unwrap();
    let (back, changes) = rows_from(&storage, &known(&gone), at("2026-12-22T03:00:00Z"));
    assert_eq!(changes.came_back, [2]);
    assert!(back[1].online && back[1].offline_since.is_none());
}

#[test]
fn what_was_counted_survives_a_light_look() {
    let disks = Disks::new();
    let storage = disks.storage(&[], &[]);
    let (mut rows, _) = rows_from(&storage, &HashMap::new(), at("2026-12-21T12:00:00Z"));
    rows[0].messages = 42;
    rows[0].bytes = 4096;
    let (next, _) = rows_from(&storage, &known(&rows), at("2026-12-21T12:05:00Z"));
    assert_eq!((next[0].messages, next[0].bytes), (42, 4096));
}

#[test]
fn a_detached_part_is_not_a_part_that_went_away() {
    let disks = Disks::new();
    disks.open_part(2, "inst", ArchiveState::Live);
    let attached = disks.storage(&[(2, true)], &[]);
    let (before, _) = rows_from(&attached, &HashMap::new(), at("2026-12-21T12:00:00Z"));
    let detached = disks.storage(&[(2, false)], &[]);
    let (_, changes) = rows_from(&detached, &known(&before), at("2026-12-21T13:00:00Z"));
    assert_eq!(
        changes.went_offline,
        [2],
        "the owner is told, whatever the cause"
    );
}

#[test]
fn the_alert_says_which_part_and_which_way() {
    assert!(alert_text(2, true).contains('2'));
    assert!(alert_text(2, true).contains("недоступен"));
    assert!(alert_text(2, false).contains("снова"));
}

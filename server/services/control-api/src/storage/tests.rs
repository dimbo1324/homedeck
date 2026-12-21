use pretty_assertions::assert_eq;
use server_common::storage::{ArchiveState, Kind};

use super::*;
use crate::storage::fixtures::Disks;

#[test]
fn the_kinds_a_part_is_active_for_come_from_the_registry() {
    let disks = Disks::new();
    disks.open_part(2, "inst", ArchiveState::Live);
    let storage = disks.storage(&[(2, true)], &[(Kind::Archive, 2), (Kind::Exports, 2)]);
    assert_eq!(kinds_of(&storage, 2), ["archive", "exports"]);
    assert_eq!(kinds_of(&storage, 1), ["backups"]);
    assert!(kinds_of(&storage, 3).is_empty());
}

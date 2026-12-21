use proptest::prelude::*;

use super::*;

fn set(targets: &[CleanupTarget]) -> BTreeSet<CleanupTarget> {
    targets.iter().copied().collect()
}

fn any_targets() -> impl Strategy<Value = BTreeSet<CleanupTarget>> {
    proptest::collection::btree_set(proptest::sample::select(CleanupTarget::ALL.to_vec()), 0..=5)
}

#[test]
fn the_database_alone_is_rebuilt_from_the_archive() {
    let codes = consequences(&set(&[CleanupTarget::Database]));
    assert!(codes.contains(&consequence::DATABASE_IS_REBUILT_FROM_ARCHIVE));
    assert!(codes.contains(&consequence::SEARCH_EMPTY_UNTIL_REINDEXED));
    assert!(!codes.contains(&consequence::SEARCH_LOSES_OLD_MESSAGES));
}

#[test]
fn the_database_with_the_archive_loses_the_old_messages_for_good() {
    let codes = consequences(&set(&[CleanupTarget::Database, CleanupTarget::Archive]));
    assert!(codes.contains(&consequence::SEARCH_LOSES_OLD_MESSAGES));
    assert!(!codes.contains(&consequence::DATABASE_IS_REBUILT_FROM_ARCHIVE));
    assert!(!codes.contains(&consequence::NO_WAY_BACK));
}

#[test]
fn the_archive_alone_leaves_the_messages_in_the_database_only() {
    let codes = consequences(&set(&[CleanupTarget::Archive]));
    assert!(codes.contains(&consequence::OLD_MESSAGES_ONLY_IN_DATABASE));
    assert!(codes.contains(&consequence::COLLECTION_RESTARTS_FROM_TELEGRAM));
    assert!(codes.contains(&consequence::COLLECTOR_RESTARTS));
}

#[test]
fn backups_say_that_none_is_left() {
    let codes = consequences(&set(&[CleanupTarget::Backups]));
    assert_eq!(codes, vec![consequence::NO_BACKUP_LEFT]);
}

#[test]
fn logs_say_that_the_containers_own_files_stay() {
    let codes = consequences(&set(&[CleanupTarget::Logs]));
    assert_eq!(
        codes,
        vec![consequence::OLD_LOGS_LOST, consequence::CONTAINER_LOGS_STAY]
    );
}

#[test]
fn losing_database_archive_and_backups_leaves_no_way_back() {
    let codes = consequences(&set(&[
        CleanupTarget::Database,
        CleanupTarget::Archive,
        CleanupTarget::Backups,
    ]));
    assert!(codes.contains(&consequence::NO_WAY_BACK));
    assert!(codes.contains(&consequence::NO_BACKUP_LEFT));
}

#[test]
fn nothing_chosen_means_no_consequence() {
    assert!(consequences(&BTreeSet::new()).is_empty());
}

#[test]
fn only_the_full_set_needs_the_phrase() {
    assert!(needs_phrase(&set(&CleanupTarget::ALL)));
    for skipped in CleanupTarget::ALL {
        let mut targets = set(&CleanupTarget::ALL);
        targets.remove(&skipped);
        assert!(!needs_phrase(&targets), "without {skipped:?}");
    }
    assert!(!needs_phrase(&BTreeSet::new()));
}

#[test]
fn the_archive_goes_first_and_the_exports_last() {
    let all = order(&set(&CleanupTarget::ALL));
    assert_eq!(all.first(), Some(&CleanupTarget::Archive));
    assert_eq!(all.last(), Some(&CleanupTarget::Exports));
    assert_eq!(all.len(), 5);
}

proptest! {
    #[test]
    fn the_order_holds_each_chosen_target_exactly_once(targets in any_targets()) {
        let ordered = order(&targets);
        prop_assert_eq!(ordered.len(), targets.len());
        let back: BTreeSet<CleanupTarget> = ordered.into_iter().collect();
        prop_assert_eq!(back, targets);
    }

    #[test]
    fn a_consequence_never_repeats_and_removing_backups_always_says_so(targets in any_targets()) {
        let codes = consequences(&targets);
        let unique: BTreeSet<&str> = codes.iter().copied().collect();
        prop_assert_eq!(unique.len(), codes.len());
        prop_assert_eq!(
            codes.contains(&consequence::NO_BACKUP_LEFT),
            targets.contains(&CleanupTarget::Backups)
        );
    }

    #[test]
    fn the_phrase_is_needed_exactly_when_everything_is_chosen(targets in any_targets()) {
        prop_assert_eq!(needs_phrase(&targets), targets.len() == CleanupTarget::ALL.len());
    }
}

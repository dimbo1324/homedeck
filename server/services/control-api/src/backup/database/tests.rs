use super::enough_space;
use crate::backup::error::BackupError;

#[test]
fn a_backup_that_needs_more_than_is_free_is_refused_with_both_numbers() {
    match enough_space(5_000, 4_999) {
        Err(BackupError::NoSpace { needed, free }) => assert_eq!((needed, free), (5_000, 4_999)),
        other => panic!("{other:?}"),
    }
}

#[test]
fn exactly_enough_space_is_enough_and_so_is_more() {
    assert!(enough_space(5_000, 5_000).is_ok());
    assert!(enough_space(0, 0).is_ok());
    assert!(enough_space(1, u64::MAX).is_ok());
}

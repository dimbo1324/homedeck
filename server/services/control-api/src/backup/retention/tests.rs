use jiff::Timestamp;

use super::*;
use crate::backup::error::BackupError;

fn folder(root: &Path, name: &str) {
    std::fs::create_dir_all(root.join(name)).expect("a folder");
}

fn names(root: &Path) -> Vec<String> {
    let mut left: Vec<String> = std::fs::read_dir(root)
        .expect("a listing")
        .map(|entry| {
            entry
                .expect("an entry")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    left.sort();
    left
}

#[test]
fn a_stamp_has_exactly_one_shape() {
    for good in ["2026-12-21T03-00-00Z", "1999-01-01T00-00-00Z"] {
        assert!(is_stamp(good), "{good}");
    }
    for bad in [
        "",
        "2026-12-21",
        "2026-12-21T03:00:00Z",
        "2026-12-21T03-00-00",
        "2026-12-21T03-00-00Z.partial",
        "../2026-12-21T03-00-00Z",
        "2026-12-21T03-00-0aZ",
        "2026-12-21T03-00-00Z/..",
        "2026-12-21.dump",
    ] {
        assert!(!is_stamp(bad), "{bad}");
    }
}

#[test]
fn a_stamp_is_the_utc_instant_to_the_second() {
    let at: Timestamp = "2026-12-21T03:04:05.987Z".parse().expect("an instant");
    assert_eq!(stamp(at), "2026-12-21T03-04-05Z");
    assert!(is_stamp(&stamp(at)));
}

#[test]
fn a_taken_stamp_moves_to_the_next_free_second() {
    let root = tempfile::tempdir().expect("a directory");
    let at: Timestamp = "2026-12-21T03:00:00Z".parse().expect("an instant");
    assert_eq!(fresh_stamp(root.path(), at), "2026-12-21T03-00-00Z");
    folder(root.path(), "2026-12-21T03-00-00Z");
    folder(root.path(), "2026-12-21T03-00-01Z.partial");
    assert_eq!(fresh_stamp(root.path(), at), "2026-12-21T03-00-02Z");
}

#[tokio::test]
async fn finished_backups_are_listed_newest_first_and_only_real_ones() {
    let root = tempfile::tempdir().expect("a directory");
    for name in [
        "2026-12-01T03-00-00Z",
        "2026-12-03T03-00-00Z",
        "2026-12-02T03-00-00Z",
    ] {
        folder(root.path(), name);
    }
    folder(root.path(), "2026-12-04T03-00-00Z.partial");
    std::fs::write(root.path().join("2026-12-05.dump"), b"old").expect("a legacy dump");
    std::fs::write(
        root.path().join("2026-12-06T03-00-00Z"),
        b"a file, not a folder",
    )
    .expect("a file");
    assert_eq!(
        finished(root.path()).await.expect("listed"),
        [
            "2026-12-03T03-00-00Z",
            "2026-12-02T03-00-00Z",
            "2026-12-01T03-00-00Z"
        ]
    );
}

#[tokio::test]
async fn a_missing_root_has_no_backups() {
    let root = tempfile::tempdir().expect("a directory");
    assert!(
        finished(&root.path().join("absent"))
            .await
            .expect("listed")
            .is_empty()
    );
    assert_eq!(
        prune(&root.path().join("absent"), 3).await.expect("pruned"),
        0
    );
    clear_partial(&root.path().join("absent"))
        .await
        .expect("nothing to clear");
}

#[tokio::test]
async fn only_the_newest_backups_are_kept_and_nothing_else_is_touched() {
    let root = tempfile::tempdir().expect("a directory");
    for day in 1..=5 {
        folder(root.path(), &format!("2026-12-{day:02}T03-00-00Z"));
    }
    folder(root.path(), "2026-12-09T03-00-00Z.partial");
    std::fs::write(root.path().join("2026-11-30.dump"), b"legacy").expect("a legacy dump");
    std::fs::write(root.path().join("notes.txt"), b"mine").expect("a file");
    assert_eq!(prune(root.path(), 2).await.expect("pruned"), 2);
    assert_eq!(
        names(root.path()),
        [
            "2026-11-30.dump",
            "2026-12-04T03-00-00Z",
            "2026-12-05T03-00-00Z",
            "2026-12-09T03-00-00Z.partial",
            "notes.txt"
        ]
    );
}

#[tokio::test]
async fn fewer_backups_than_the_limit_are_all_kept_and_zero_keeps_everything() {
    let root = tempfile::tempdir().expect("a directory");
    for day in 1..=3 {
        folder(root.path(), &format!("2026-12-{day:02}T03-00-00Z"));
    }
    assert_eq!(prune(root.path(), 14).await.expect("pruned"), 3);
    assert_eq!(prune(root.path(), 0).await.expect("pruned"), 3);
    assert_eq!(names(root.path()).len(), 3);
}

#[tokio::test]
async fn a_root_that_is_a_file_is_an_io_error() {
    let root = tempfile::tempdir().expect("a directory");
    let file = root.path().join("file");
    std::fs::write(&file, b"x").expect("a file");
    assert!(matches!(finished(&file).await, Err(BackupError::Io(_))));
}

#[tokio::test]
async fn a_crashed_backups_leftovers_are_cleared_and_finished_ones_are_not() {
    let root = tempfile::tempdir().expect("a directory");
    folder(root.path(), "2026-12-01T03-00-00Z");
    folder(root.path(), "2026-12-02T03-00-00Z.partial");
    std::fs::write(root.path().join("manifest.json.partial"), b"x").expect("a file");
    clear_partial(root.path()).await.expect("cleared");
    assert_eq!(names(root.path()), ["2026-12-01T03-00-00Z"]);
}

#[test]
fn the_guard_removes_its_folder_unless_it_is_kept() {
    let root = tempfile::tempdir().expect("a directory");
    let gone = root.path().join("gone.partial");
    let kept = root.path().join("kept.partial");
    std::fs::create_dir_all(gone.join("tmp")).expect("a folder");
    std::fs::create_dir_all(&kept).expect("a folder");
    drop(PartialGuard::new(gone.clone()));
    PartialGuard::new(kept.clone()).keep();
    assert!(!gone.exists());
    assert!(kept.exists());
}

#[tokio::test]
async fn an_id_that_is_not_a_stamp_is_refused_before_it_touches_a_path() {
    let root = tempfile::tempdir().expect("a directory");
    assert!(matches!(
        read_manifest(root.path(), "../etc").await,
        Err(BackupError::BadId)
    ));
    assert!(matches!(
        read_manifest(root.path(), "2026-12-21T03-00-00Z").await,
        Err(BackupError::NotFound)
    ));
}

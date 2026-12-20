use super::{BackupError, KEEP, prune};
use crate::failure::ApiFailure;
use axum::http::StatusCode;

fn touch(dir: &std::path::Path, name: &str) {
    std::fs::write(dir.join(name), b"dump").expect("a file");
}

#[tokio::test]
async fn only_the_newest_fourteen_dumps_are_kept() {
    let dir = tempfile::tempdir().expect("a directory");
    for day in 1..=20 {
        touch(dir.path(), &format!("2026-12-{day:02}.dump"));
    }
    let kept = prune(dir.path()).await.expect("pruned");
    assert_eq!(kept, KEEP);
    let mut left: Vec<String> = std::fs::read_dir(dir.path())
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
    assert_eq!(left.len(), 14);
    assert_eq!(left.first().map(String::as_str), Some("2026-12-07.dump"));
    assert_eq!(left.last().map(String::as_str), Some("2026-12-20.dump"));
}

#[tokio::test]
async fn fewer_than_fourteen_dumps_are_all_kept() {
    let dir = tempfile::tempdir().expect("a directory");
    for day in 1..=3 {
        touch(dir.path(), &format!("2026-12-{day:02}.dump"));
    }
    assert_eq!(prune(dir.path()).await.expect("pruned"), 3);
    assert_eq!(std::fs::read_dir(dir.path()).expect("a listing").count(), 3);
}

#[tokio::test]
async fn other_files_and_partial_dumps_are_never_touched_or_counted() {
    let dir = tempfile::tempdir().expect("a directory");
    for day in 1..=16 {
        touch(dir.path(), &format!("2026-12-{day:02}.dump"));
    }
    touch(dir.path(), "2026-12-17.dump.partial");
    touch(dir.path(), "notes.txt");
    std::fs::create_dir(dir.path().join("2020-01-01.dump")).expect("a directory named like a dump");
    assert_eq!(prune(dir.path()).await.expect("pruned"), 14);
    assert!(dir.path().join("2026-12-17.dump.partial").exists());
    assert!(dir.path().join("notes.txt").exists());
    assert!(dir.path().join("2020-01-01.dump").exists());
    assert!(!dir.path().join("2026-12-01.dump").exists());
    assert!(!dir.path().join("2026-12-02.dump").exists());
    assert!(dir.path().join("2026-12-03.dump").exists());
}

#[tokio::test]
async fn an_empty_directory_keeps_nothing() {
    let dir = tempfile::tempdir().expect("a directory");
    assert_eq!(prune(dir.path()).await.expect("pruned"), 0);
}

#[tokio::test]
async fn a_missing_directory_is_an_io_error() {
    let dir = tempfile::tempdir().expect("a directory");
    let error = prune(&dir.path().join("absent"))
        .await
        .expect_err("an error");
    assert!(matches!(error, BackupError::Io(_)));
}

#[test]
fn a_busy_backup_is_a_conflict_and_other_failures_are_internal() {
    assert_eq!(
        ApiFailure::from(BackupError::Busy).status(),
        StatusCode::CONFLICT
    );
    assert_eq!(
        ApiFailure::from(BackupError::Dump("x".into())).status(),
        StatusCode::INTERNAL_SERVER_ERROR
    );
}

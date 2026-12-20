use super::{measure, usage};

#[cfg(unix)]
#[tokio::test]
async fn a_real_directory_reports_its_volume() {
    let dir = tempfile::tempdir().expect("a directory");
    let report = usage(dir.path().to_path_buf()).await.expect("a report");
    assert!(report.total_bytes > 0);
    assert!(report.free_bytes <= report.total_bytes);
    assert_eq!(report.path, dir.path().display().to_string());
}

#[tokio::test]
async fn a_path_that_does_not_exist_reports_nothing() {
    let dir = tempfile::tempdir().expect("a directory");
    assert!(usage(dir.path().join("absent")).await.is_none());
    assert!(measure(&dir.path().join("absent")).is_none());
}

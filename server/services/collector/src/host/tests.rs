use std::path::Path;

use tokio::sync::mpsc;

use super::*;

fn host(root: &Path) -> Host {
    let mut env = ServiceEnv::from_env("collector").unwrap();
    env.paths.archive = root.join("archive");
    env.paths.config = root.join("config");
    env.paths.session = root.join("session");
    std::fs::create_dir_all(&env.paths.config).unwrap();
    let (events, _receiver) = mpsc::unbounded_channel();
    Host::new(env, Arc::new(StatusCache::new()), events)
}

#[test]
fn without_credentials_the_collector_is_not_configured_not_broken() {
    let dir = tempfile::tempdir().unwrap();
    let failure = host(dir.path()).build_config().err().expect("a refusal");
    assert_eq!(failure.code, "not_configured");
    assert_eq!(failure.state, run_state::NOT_CONFIGURED);
}

#[test]
fn a_damaged_settings_file_is_an_error_with_its_own_code() {
    let dir = tempfile::tempdir().unwrap();
    let host = host(dir.path());
    std::fs::write(host.env.paths.telegram_json(), "{ nope").unwrap();
    let failure = host.build_config().err().expect("a refusal");
    assert_eq!(failure.code, "invalid_settings");
    assert_eq!(failure.state, run_state::ERROR);
}

#[test]
fn a_start_refusal_maps_to_a_failure_of_the_right_kind() {
    let not_configured = Failure::from_start(&TelegramError::NotConfigured);
    assert_eq!(not_configured.state, run_state::NOT_CONFIGURED);
    let busy = Failure::from_start(&TelegramError::ArchiveBusy);
    assert_eq!(
        (busy.code.as_str(), busy.state),
        ("archive_busy", run_state::ERROR)
    );
}

#[test]
fn recording_a_failure_shows_in_the_status_and_in_the_answers() {
    let dir = tempfile::tempdir().unwrap();
    let host = host(dir.path());
    assert!(
        matches!(host.not_running(), CollectorReply::Error { ref code, .. } if code == "not_running")
    );
    host.record(Failure::not_configured("no credentials"));
    assert_eq!(host.cache.run_state(), "not_configured");
    assert_eq!(host.cache.snapshot().warnings, ["no credentials"]);
    assert!(
        matches!(host.not_running(), CollectorReply::Error { ref code, .. } if code == "not_configured")
    );
    assert!(host.current().is_none());
}

#[test]
fn the_noop_probe_never_sees_chatimport() {
    assert!(!NoForeignWriter.chatimport_running());
}

#[test]
fn data_folders_are_created_and_a_blocked_one_is_an_io_failure() {
    let dir = tempfile::tempdir().unwrap();
    let made = dir.path().join("a/b");
    assert!(prepare_dir(&made).is_ok());
    assert!(made.is_dir());
    let file = dir.path().join("file");
    std::fs::write(&file, b"x").unwrap();
    assert_eq!(prepare_dir(&file.join("inside")).unwrap_err().code, "io");
}

#[tokio::test]
async fn the_lifecycle_reports_not_configured_and_stops_on_cancel() {
    let dir = tempfile::tempdir().unwrap();
    let host = Arc::new(host(dir.path()));
    let cancel = CancellationToken::new();
    let task = tokio::spawn(Arc::clone(&host).run(cancel.clone()));
    for _ in 0..50 {
        if host.cache.run_state() == "not_configured" {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert_eq!(host.cache.run_state(), "not_configured");
    cancel.cancel();
    tokio::time::timeout(Duration::from_secs(5), task)
        .await
        .unwrap()
        .unwrap();
}

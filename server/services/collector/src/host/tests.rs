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

mod active_part {
    use server_common::storage::{ArchiveState, PartEntry, PartMeta, Registry};

    use super::*;

    struct Disks {
        dir: tempfile::TempDir,
    }

    impl Disks {
        fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            std::fs::create_dir_all(dir.path().join("data/config")).unwrap();
            Self { dir }
        }

        fn site(&self) -> Site {
            let mut env = ServiceEnv::from_env("collector").unwrap();
            let data = self.dir.path().join("data");
            env.paths.archive = data.join("archive");
            env.paths.config = data.join("config");
            Site {
                paths: env.paths,
                parts_root: self.dir.path().join("parts"),
            }
        }

        fn registry(&self, active: u32, attached: bool) {
            let at = "2026-12-01T00:00:00Z".parse().unwrap();
            let mut registry = Registry::single();
            registry.installation = "inst".to_string();
            registry = registry
                .with_part(PartEntry {
                    number: 2,
                    host_path: "E:/two".to_string(),
                    opened_at: at,
                    attached,
                })
                .unwrap();
            registry
                .with_active(server_common::storage::Kind::Archive, active)
                .unwrap()
                .write(&self.site().paths.config.join("storage.toml"))
                .unwrap();
        }

        fn part_two(&self, installation: &str, state: ArchiveState) {
            let root = self.dir.path().join("parts/2");
            std::fs::create_dir_all(root.join("archive")).unwrap();
            let mut meta = PartMeta::new(2, installation, "2026-12-01T00:00:00Z".parse().unwrap());
            meta.archive = state;
            meta.write(&root.join("part.json")).unwrap();
        }
    }

    #[test]
    fn without_a_registry_the_archive_is_part_ones_and_is_created() {
        let disks = Disks::new();
        let root = active_archive(&disks.site()).unwrap();
        assert_eq!(root, disks.site().paths.archive);
        assert!(root.is_dir());
    }

    #[test]
    fn the_archive_follows_the_registry_to_the_active_part() {
        let disks = Disks::new();
        disks.registry(2, true);
        disks.part_two("inst", ArchiveState::Live);
        let root = active_archive(&disks.site()).unwrap();
        assert_eq!(root, disks.dir.path().join("parts/2/archive"));
        assert!(
            !disks.site().paths.archive.exists(),
            "part 1 is not touched"
        );
    }

    #[test]
    fn a_switch_that_stopped_after_the_registry_is_completed_at_the_start() {
        let disks = Disks::new();
        disks.registry(2, true);
        disks.part_two("inst", ArchiveState::Copied);
        active_archive(&disks.site()).unwrap();
        let meta = disks.site().storage().unwrap().read_meta(2).unwrap();
        assert_eq!(meta.archive, ArchiveState::Live);
    }

    #[test]
    fn a_registry_that_cannot_be_read_is_a_failure_and_never_part_one() {
        let disks = Disks::new();
        std::fs::write(
            disks.site().paths.config.join("storage.toml"),
            "installation = [",
        )
        .unwrap();
        let failure = active_archive(&disks.site()).unwrap_err();
        assert_eq!(failure.code, "storage_registry");
        assert!(
            !disks.site().paths.archive.exists(),
            "nothing was created in part 1"
        );
    }

    #[test]
    fn an_active_part_that_is_not_there_is_a_failure_and_writes_nowhere_else() {
        let disks = Disks::new();
        disks.registry(2, true);
        let failure = active_archive(&disks.site()).unwrap_err();
        assert_eq!(failure.code, "part_offline");
        assert!(!disks.site().paths.archive.exists());
    }

    #[test]
    fn a_disk_of_another_installation_is_never_written_to() {
        let disks = Disks::new();
        disks.registry(2, true);
        disks.part_two("someone-else", ArchiveState::Live);
        let failure = active_archive(&disks.site()).unwrap_err();
        assert_eq!(failure.code, "part_unverified");
    }
}

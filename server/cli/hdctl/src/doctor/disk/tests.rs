use pretty_assertions::assert_eq;
use server_common::config::StorageConfig;

use super::{DiskFacts, Reading, Target, Volume, by_device, gather, judge, volume_of};
use crate::doctor::finding::Status;
use crate::layout::{Layout, Mode, Vars, data_paths};

const GIB: u64 = 1024 * 1024 * 1024;

fn volume(mount: &str, total_gib: u64, free_gib: u64) -> Volume {
    Volume {
        mount: mount.to_string(),
        total: total_gib * GIB,
        available: free_gib * GIB,
    }
}

fn target(label: &str, path: &str) -> Target {
    Target {
        label: label.to_string(),
        path: path.to_string(),
    }
}

#[test]
fn the_longest_mount_point_wins_on_unix_paths() {
    let volumes = [
        volume("/", 100, 50),
        volume("/data", 500, 100),
        volume("/database", 10, 1),
    ];
    assert_eq!(
        volume_of("/data/archive", &volumes)
            .expect("a volume")
            .mount,
        "/data"
    );
    assert_eq!(
        volume_of("/data", &volumes).expect("a volume").mount,
        "/data"
    );
    assert_eq!(
        volume_of("/database/x", &volumes).expect("a volume").mount,
        "/database"
    );
    assert_eq!(volume_of("/etc/x", &volumes).expect("a volume").mount, "/");
    assert!(volume_of("relative", &volumes).is_none());
}

#[test]
fn windows_drives_match_whatever_the_slashes_and_the_case() {
    let volumes = [volume("C:\\", 476, 20), volume("D:\\", 931, 400)];
    assert_eq!(
        volume_of("D:/homedeck-data/archive", &volumes)
            .expect("a volume")
            .mount,
        "D:\\"
    );
    assert_eq!(
        volume_of("d:\\homedeck-data", &volumes)
            .expect("a volume")
            .mount,
        "D:\\"
    );
    assert_eq!(
        volume_of("\\\\?\\C:\\Users\\x", &volumes)
            .expect("a volume")
            .mount,
        "C:\\"
    );
    assert_eq!(volume_of("C:\\", &volumes).expect("a volume").mount, "C:\\");
    assert!(volume_of("E:/x", &volumes).is_none());
}

fn facts(volumes: Vec<Volume>, targets: Vec<Target>) -> DiskFacts {
    DiskFacts::Known { volumes, targets }
}

#[test]
fn the_thresholds_of_the_storage_section_decide_the_status() {
    let storage = StorageConfig::default();
    let cases = [
        (50, Status::Ok),
        (10, Status::Ok),
        (9, Status::Warning),
        (5, Status::Warning),
        (4, Status::Problem),
        (0, Status::Problem),
    ];
    for (free, expected) in cases {
        let found = judge(
            &facts(
                vec![volume("/data", 100, free)],
                vec![target("archive", "/data/archive")],
            ),
            &storage,
        );
        assert_eq!(found[0].status, expected, "{free} % free");
        assert_eq!(found[0].fix.is_some(), expected != Status::Ok);
    }
}

#[test]
fn custom_thresholds_move_the_boundaries() {
    let storage = StorageConfig {
        warn_free_percent: 30.0,
        critical_free_percent: 20.0,
    };
    let at = |free| {
        judge(
            &facts(
                vec![volume("/d", 100, free)],
                vec![target("archive", "/d/a")],
            ),
            &storage,
        )[0]
        .status
    };
    assert_eq!(at(25), Status::Warning);
    assert_eq!(at(19), Status::Problem);
    assert_eq!(at(31), Status::Ok);
}

#[test]
fn several_targets_on_one_volume_make_one_finding_that_names_them() {
    let found = judge(
        &facts(
            vec![volume("D:\\", 931, 400), volume("C:\\", 476, 20)],
            vec![
                target("archive", "D:/homedeck-data/archive"),
                target("backups", "D:/homedeck-data/backups"),
                target("Docker's disk image on Docker Desktop", "C:\\"),
            ],
        ),
        &StorageConfig::default(),
    );
    assert_eq!(found.len(), 2);
    let by_title = |title: &str| {
        found
            .iter()
            .find(|finding| finding.title == title)
            .expect("a finding")
    };
    assert_eq!(
        by_title("Volume D:\\").detail,
        "400.0 GiB free of 931.0 GiB (43.0 %); holds archive, backups"
    );
    assert_eq!(by_title("Volume D:\\").status, Status::Ok);
    assert_eq!(by_title("Volume C:\\").status, Status::Problem);
}

#[test]
fn a_target_on_no_known_volume_is_not_checked_rather_than_ok() {
    let found = judge(
        &facts(
            vec![volume("/data", 100, 50)],
            vec![target("archive", "/elsewhere/archive")],
        ),
        &StorageConfig::default(),
    );
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].status, Status::NotChecked);
    assert_eq!(found[0].detail, "no volume found for archive");
}

#[test]
fn a_volume_that_reports_no_size_is_not_judged() {
    let found = judge(
        &facts(
            vec![volume("/data", 0, 0)],
            vec![target("archive", "/data/archive")],
        ),
        &StorageConfig::default(),
    );
    assert_eq!(found[0].status, Status::NotChecked);
}

#[test]
fn nothing_visible_is_not_checked() {
    let found = judge(
        &DiskFacts::NotChecked("no folder".to_string()),
        &StorageConfig::default(),
    );
    assert_eq!(found[0].status, Status::NotChecked);
    assert_eq!(found[0].detail, "no folder");
}

#[tokio::test]
async fn the_real_volumes_hold_a_real_folder() {
    let dir = tempfile::tempdir().expect("a directory");
    std::fs::create_dir_all(dir.path().join("archive")).expect("a folder");
    let layout = Layout {
        mode: Mode::Host,
        deploy_dir: None,
        dotenv: None,
        vars: Vars::new(),
        data_dir: None,
        secrets_dir: None,
        paths: Some(data_paths(dir.path())),
    };
    match gather(&layout).await {
        DiskFacts::Known { targets, .. } => {
            assert_eq!(targets.len(), 1);
            assert_eq!(targets[0].label, "archive");
        }
        DiskFacts::NotChecked(reason) => {
            assert!(reason.contains("volumes"), "{reason}");
        }
    }
}

#[tokio::test]
async fn without_a_visible_folder_the_check_says_so() {
    let layout = Layout {
        mode: Mode::Container,
        deploy_dir: None,
        dotenv: None,
        vars: Vars::new(),
        data_dir: None,
        secrets_dir: None,
        paths: Some(data_paths(std::path::Path::new("/definitely/not/here"))),
    };
    assert!(matches!(gather(&layout).await, DiskFacts::NotChecked(_)));
}

#[test]
fn a_registry_that_cannot_be_read_is_said_and_not_taken_for_one_part() {
    use crate::layout::{Layout, Mode, Vars, data_paths};

    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("config")).unwrap();
    std::fs::create_dir_all(dir.path().join("archive")).unwrap();
    std::fs::write(dir.path().join("config/storage.toml"), "installation = [").unwrap();
    let layout = Layout {
        mode: Mode::Host,
        deploy_dir: None,
        dotenv: None,
        vars: Vars::new(),
        data_dir: Some(dir.path().to_path_buf()),
        secrets_dir: None,
        paths: Some(data_paths(dir.path())),
    };
    let facts = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap()
        .block_on(gather(&layout));
    assert!(matches!(facts, DiskFacts::NotChecked(reason) if reason.contains("registry")));
}

#[test]
fn folders_mounted_from_one_host_disk_are_one_volume_and_never_the_containers_own() {
    let host = Reading {
        device: 7,
        total: 476 * GIB,
        available: 20 * GIB,
    };
    let other = Reading {
        device: 9,
        total: 931 * GIB,
        available: 400 * GIB,
    };
    let found = judge(
        &by_device(
            vec![
                (host, target("archive", "/data/archive")),
                (host, target("backups", "/data/backups")),
                (other, target("storage part 2", "/data/parts/2")),
            ],
            vec![target("models", "relative")],
        ),
        &StorageConfig::default(),
    );
    assert_eq!(found.len(), 3);
    assert_eq!(found[0].title, "Volume /data/archive");
    assert_eq!(found[0].status, Status::Problem);
    assert!(found[0].detail.ends_with("holds archive, backups"));
    assert_eq!(found[1].title, "Volume /data/parts/2");
    assert_eq!(found[1].status, Status::Ok);
    assert_eq!(found[2].status, Status::NotChecked);
}

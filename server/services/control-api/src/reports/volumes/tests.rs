use pretty_assertions::assert_eq;
use proptest::prelude::*;
use server_common::env::DataPaths;

use super::*;

const ROLES: [&str; 6] = [
    "archive", "backups", "config", "exports", "models", "session",
];

fn reading(role: &'static str, device: u64, total: u64, free: u64) -> Reading {
    Reading {
        role,
        device,
        total_bytes: total,
        free_bytes: free,
    }
}

fn paths_under(root: &Path) -> DataPaths {
    DataPaths {
        archive: root.join("archive"),
        config: root.join("config"),
        exports: root.join("exports"),
        backups: root.join("backups"),
        models: root.join("models"),
        session: root.join("session"),
    }
}

#[test]
fn the_six_folders_are_listed_with_their_roles_in_order() {
    let paths = paths_under(Path::new("/data"));
    let listed = folders(&paths);
    let roles: Vec<&str> = listed.iter().map(|(role, _)| *role).collect();
    assert_eq!(roles, ROLES);
    assert_eq!(listed[0].1, PathBuf::from("/data/archive"));
    assert_eq!(listed[5].1, PathBuf::from("/data/session"));
}

#[test]
fn folders_on_one_device_are_one_volume_named_by_their_sorted_roles() {
    let volumes = group(vec![
        reading("exports", 7, 1000, 400),
        reading("archive", 7, 1000, 400),
        reading("models", 9, 500, 100),
    ]);
    assert_eq!(volumes.len(), 2);
    assert_eq!(volumes[0].key, "archive+exports");
    assert_eq!(volumes[0].roles, vec!["archive", "exports"]);
    assert_eq!(volumes[0].total_bytes, 1000);
    assert_eq!(volumes[0].free_bytes, 400);
    assert_eq!(volumes[1].key, "models");
    assert_eq!(volumes[1].roles, vec!["models"]);
}

#[test]
fn volumes_come_out_sorted_by_key_whatever_the_device_numbers() {
    let volumes = group(vec![
        reading("session", 1, 100, 50),
        reading("archive", 2, 100, 50),
        reading("config", 3, 100, 50),
    ]);
    let keys: Vec<&str> = volumes.iter().map(|volume| volume.key.as_str()).collect();
    assert_eq!(keys, ["archive", "config", "session"]);
}

#[test]
fn nothing_measured_is_no_volume() {
    assert_eq!(group(Vec::new()), Vec::<Volume>::new());
}

#[test]
fn a_volume_with_no_size_never_looks_full() {
    let empty = Volume {
        key: "archive".into(),
        roles: vec!["archive"],
        total_bytes: 0,
        free_bytes: 0,
    };
    assert_eq!(empty.free_percent(), 100.0);
}

#[test]
fn free_percent_is_free_over_total() {
    let volume = |total, free| Volume {
        key: "archive".into(),
        roles: vec!["archive"],
        total_bytes: total,
        free_bytes: free,
    };
    assert_eq!(volume(1000, 250).free_percent(), 25.0);
    assert_eq!(volume(1000, 0).free_percent(), 0.0);
    assert_eq!(volume(1000, 1000).free_percent(), 100.0);
}

#[test]
fn a_volume_knows_which_folders_it_holds_and_turns_into_a_figure() {
    let volume = Volume {
        key: "archive+backups".into(),
        roles: vec!["archive", "backups"],
        total_bytes: 2000,
        free_bytes: 500,
    };
    assert!(volume.holds("archive"));
    assert!(volume.holds("backups"));
    assert!(!volume.holds("exports"));
    assert!(!volume.holds("arch"));
    assert_eq!(
        volume.figure(),
        VolumeFigure {
            volume: "archive+backups".into(),
            roles: vec!["archive".into(), "backups".into()],
            total_bytes: 2000,
            free_bytes: 500,
            free_percent: 25.0,
        }
    );
}

proptest! {
    #[test]
    fn every_folder_lands_in_exactly_one_volume_and_volumes_equal_devices(
        devices in proptest::collection::vec(0u64..4, 6),
        total in 1u64..1_000_000,
    ) {
        let readings: Vec<Reading> = ROLES
            .iter()
            .zip(devices.iter())
            .map(|(role, device)| reading(*role, *device, total, total / 2))
            .collect();
        let volumes = group(readings);
        let mut distinct = devices.clone();
        distinct.sort_unstable();
        distinct.dedup();
        prop_assert_eq!(volumes.len(), distinct.len());
        let mut seen: Vec<&str> = volumes.iter().flat_map(|volume| volume.roles.iter().copied()).collect();
        seen.sort_unstable();
        prop_assert_eq!(seen, ROLES.to_vec());
        for volume in &volumes {
            prop_assert_eq!(volume.key.clone(), volume.roles.join("+"));
            prop_assert!(volume.roles.windows(2).all(|pair| pair[0] < pair[1]));
        }
        prop_assert!(volumes.windows(2).all(|pair| pair[0].key < pair[1].key));
    }

    #[test]
    fn the_free_percent_stays_between_zero_and_a_hundred_when_free_fits_in_total(
        total in 0u64..u64::MAX / 2,
        share in 0.0f64..=1.0,
    ) {
        let free = (total as f64 * share) as u64;
        let volume = Volume {
            key: "x".into(),
            roles: vec!["archive"],
            total_bytes: total,
            free_bytes: free.min(total),
        };
        let percent = volume.free_percent();
        prop_assert!(percent >= 0.0 && percent <= 100.0 + 1e-9, "{percent}");
    }
}

#[cfg(unix)]
#[tokio::test]
async fn folders_under_one_mount_are_measured_as_one_volume_and_a_missing_one_is_left_out() {
    let root = tempfile::tempdir().expect("a directory");
    let paths = paths_under(root.path());
    for (role, path) in folders(&paths) {
        if role != "session" {
            std::fs::create_dir_all(path).expect("a folder");
        }
    }
    let volumes = measure(&paths).await;
    assert_eq!(volumes.len(), 1);
    assert_eq!(volumes[0].key, "archive+backups+config+exports+models");
    assert!(volumes[0].total_bytes > 0);
    assert!(volumes[0].free_bytes <= volumes[0].total_bytes);
    assert!(!volumes[0].holds("session"));
}

#[tokio::test]
async fn folders_that_do_not_exist_are_not_measured_at_all() {
    let root = tempfile::tempdir().expect("a directory");
    let volumes = measure(&paths_under(&root.path().join("nowhere"))).await;
    assert!(volumes.is_empty());
}

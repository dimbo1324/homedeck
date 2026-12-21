use server_common::storage::{PartDirs, PartEntry, PartMeta, Registry};

use super::*;

fn storage(dir: &Path, active_backups: u32, attached: bool) -> Storage {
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
    registry = registry.with_active(Kind::Backups, active_backups).unwrap();
    Storage::new(
        registry,
        PartDirs::under(&dir.join("data")),
        dir.join("parts"),
        dir.join("data/config/storage.toml"),
    )
}

fn disks() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("data/archive")).unwrap();
    std::fs::create_dir_all(dir.path().join("parts/2/backups")).unwrap();
    PartMeta::new(2, "inst", "2026-12-01T00:00:00Z".parse().unwrap())
        .write(&dir.path().join("parts/2/part.json"))
        .unwrap();
    dir
}

#[test]
fn writes_go_to_the_active_part_and_reads_cover_every_online_one() {
    let dir = disks();
    let moved = storage(dir.path(), 2, true);
    assert_eq!(
        write_dir(&moved, Kind::Backups),
        dir.path().join("parts/2/backups")
    );
    assert_eq!(
        write_dir(&moved, Kind::Archive),
        dir.path().join("data/archive")
    );
    let numbers: Vec<u32> = read_dirs(&moved, Kind::Backups)
        .into_iter()
        .map(|(number, _)| number)
        .collect();
    assert_eq!(numbers, [1, 2]);
}

#[test]
fn a_part_that_is_not_online_is_not_read_from() {
    let dir = disks();
    std::fs::remove_file(dir.path().join("parts/2/part.json")).unwrap();
    let away = storage(dir.path(), 1, true);
    let numbers: Vec<u32> = read_dirs(&away, Kind::Backups)
        .into_iter()
        .map(|(number, _)| number)
        .collect();
    assert_eq!(numbers, [1]);
    assert_eq!(away.offline_parts(), [2]);
}

#[test]
fn the_effective_paths_point_at_the_active_part() {
    let dir = disks();
    let moved = storage(dir.path(), 2, true);
    let paths = DataPaths {
        archive: "/data/archive".into(),
        config: "/data/config".into(),
        exports: "/data/exports".into(),
        backups: "/data/backups".into(),
        models: "/data/models".into(),
        session: "/data/session".into(),
    };
    let shown = effective(&paths, &moved);
    assert_eq!(shown.backups, dir.path().join("parts/2/backups"));
    assert_eq!(shown.models, paths.models);
}

#[test]
fn a_backup_is_found_in_the_part_that_holds_it() {
    let dir = disks();
    std::fs::create_dir_all(
        dir.path()
            .join("parts/2/backups/postgres/2026-12-21T03-00-00Z"),
    )
    .unwrap();
    let roots = vec![
        (1, dir.path().join("data/backups/postgres")),
        (2, dir.path().join("parts/2/backups/postgres")),
    ];
    assert_eq!(
        holder(&roots, "2026-12-21T03-00-00Z"),
        Some(roots[1].1.as_path())
    );
    assert_eq!(holder(&roots, "2026-12-22T03-00-00Z"), None);
}

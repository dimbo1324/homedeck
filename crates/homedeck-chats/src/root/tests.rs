use std::cell::Cell;

use super::*;

fn archive(home: &Path) -> PathBuf {
    let root = home.join("archive");
    for (name, text) in [
        ("alpha_-1/state.json", "{}"),
        ("alpha_-1/2026-11_001.jsonl", "line\n"),
        ("alpha_-1/media/2026-11/5.jpg", "picture"),
        ("beta_-2/state.json", "{}"),
        ("_trim_log.jsonl", "log\n"),
    ] {
        let path = root.join(name);
        fs::create_dir_all(path.parent().expect("a parent")).expect("create");
        fs::write(path, text).expect("write");
    }
    root
}

fn files(root: &Path) -> Vec<(String, Vec<u8>)> {
    let mut found: Vec<_> = crate::fileio::walk_files(root, |_| false)
        .map(|entry| entry.expect("an entry").path)
        .filter(|path| path.file_name().is_some_and(|name| name != LOCK_FILE))
        .map(|path| {
            let name = path.strip_prefix(root).expect("inside");
            (
                name.to_string_lossy().into_owned(),
                fs::read(&path).expect("read"),
            )
        })
        .collect();
    found.sort();
    found
}

#[test]
fn a_move_on_one_volume_takes_everything_but_the_lock() {
    let home = tempfile::tempdir().expect("home");
    let old = archive(home.path());
    let before = files(&old);
    let new = home.path().join("moved");
    let lock = ArchiveLock::acquire(&old).expect("lock");

    let report = move_root(&lock, &new, &[]).expect("moved");

    assert!(report.left_behind.is_empty());
    assert_eq!(files(&new), before);
    assert!(files(&old).is_empty());
}

#[test]
fn a_root_move_that_fails_half_way_leaves_the_source_whole() {
    let home = tempfile::tempdir().expect("home");
    let old = archive(home.path());
    let before = files(&old);
    let new = home.path().join("moved");
    let lock = ArchiveLock::acquire(&old).expect("lock");
    let calls = Cell::new(0);

    let outcome = move_root_with(&lock, &new, &[], &|from, to| {
        calls.set(calls.get() + 1);
        if calls.get() == 2 {
            return Err(io::Error::other("the disk went away"));
        }
        fs::rename(from, to)
    });

    assert!(matches!(outcome, Err(ChatsError::Io { .. })));
    assert_eq!(files(&old), before);
    assert!(files(&new).is_empty());
}

#[test]
fn a_move_to_another_volume_copies_compares_and_then_deletes() {
    let home = tempfile::tempdir().expect("home");
    let old = archive(home.path());
    let before = files(&old);
    let new = home.path().join("moved");
    let lock = ArchiveLock::acquire(&old).expect("lock");

    let report = move_root_with(&lock, &new, &[], &|_, _| {
        Err(io::Error::from(io::ErrorKind::CrossesDevices))
    })
    .expect("moved");

    assert!(report.left_behind.is_empty());
    assert_eq!(files(&new), before);
    assert!(files(&old).is_empty());
}

#[test]
fn a_root_inside_the_private_folders_is_refused_however_it_is_spelled() {
    let home = tempfile::tempdir().expect("home");
    let old = archive(home.path());
    let private = home.path().join("Settings");
    fs::create_dir_all(&private).expect("create");
    let refused = |new: PathBuf| {
        matches!(
            validate_new_root(&new, &old, std::slice::from_ref(&private), true),
            Err(ChatsError::InvalidRoot(_))
        )
    };
    assert!(refused(private.clone()));
    assert!(refused(private.join("deeper/archive")));
    assert!(refused(home.path().join("SETTINGS/archive")));
    assert!(refused(home.path().join("archive/../Settings/archive")));
    assert!(refused(home.path().to_path_buf()), "it would contain them");
    assert!(refused(old.join("inside")));
    assert!(refused(old.clone()));
    assert!(!refused(home.path().join("Settings-archive")));
}

#[test]
fn an_occupied_folder_is_accepted_only_with_chats_and_without_a_move() {
    let home = tempfile::tempdir().expect("home");
    let old = archive(&home.path().join("one"));
    let other = archive(&home.path().join("two"));
    let foreign = home.path().join("foreign");
    fs::create_dir_all(&foreign).expect("create");
    fs::write(foreign.join("photo.jpg"), b"x").expect("write");

    assert!(validate_new_root(&other, &old, &[], false).is_ok());
    assert!(validate_new_root(&other, &old, &[], true).is_err());
    assert!(validate_new_root(&foreign, &old, &[], false).is_err());
}

#[test]
fn the_setting_wins_then_an_existing_archive_then_the_default() {
    let home = tempfile::tempdir().expect("home");
    let desktop = home.path().join("Desktop");
    let set = home.path().join("chosen");
    assert_eq!(resolve(Some(&set), &desktop).source, RootSource::Setting);
    assert_eq!(resolve(None, &desktop).source, RootSource::Default);
    let existing = desktop.join(DEFAULT_FOLDER);
    fs::create_dir_all(existing.join("a_-1")).expect("create");
    fs::write(existing.join("a_-1/state.json"), b"{}").expect("write");
    let found = resolve(None, &desktop);
    assert_eq!(found.source, RootSource::ExistingArchive);
    assert_eq!(found.path, existing);
}

#[test]
fn onedrive_is_recognised_by_name_and_by_its_variables() {
    let home = tempfile::tempdir().expect("home");
    let cloud = home.path().join("Cloud");
    assert!(is_cloud_synced(
        &home.path().join("OneDrive - Work/Desktop"),
        &[]
    ));
    assert!(is_cloud_synced(
        &cloud.join("archive"),
        std::slice::from_ref(&cloud)
    ));
    assert!(!is_cloud_synced(
        &home.path().join("archive"),
        &[cloud, PathBuf::new()]
    ));
}

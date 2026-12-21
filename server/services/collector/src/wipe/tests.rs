use super::*;

fn chat_folder(root: &Path, name: &str, files: &[(&str, usize)]) {
    let folder = root.join(name);
    fs::create_dir_all(&folder).unwrap();
    for (file, size) in files {
        fs::write(folder.join(file), vec![b'x'; *size]).unwrap();
    }
}

#[test]
fn every_chat_folder_goes_and_the_root_stays() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("archive");
    chat_folder(
        &root,
        "one_1",
        &[("state.json", 10), ("2026-12_001.jsonl", 30)],
    );
    chat_folder(&root, "two_2", &[("state.json", 5)]);
    let wiped = wipe_archive(&root).unwrap();
    assert_eq!(
        wiped,
        Wiped {
            chats: 2,
            files: 3,
            bytes: 45
        }
    );
    assert!(root.is_dir());
    assert_eq!(fs::read_dir(&root).unwrap().count(), 0);
}

#[test]
fn service_files_beside_the_folders_are_kept() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().to_path_buf();
    fs::write(root.join("_lock"), "").unwrap();
    fs::create_dir(root.join("_service")).unwrap();
    chat_folder(&root, "one_1", &[("state.json", 1)]);
    let wiped = wipe_archive(&root).unwrap();
    assert_eq!(wiped.chats, 1);
    assert!(root.join("_lock").exists());
    assert!(root.join("_service").is_dir());
    assert!(!root.join("one_1").exists());
}

#[test]
fn a_missing_root_is_an_empty_wipe() {
    let dir = tempfile::tempdir().unwrap();
    let wiped = wipe_archive(&dir.path().join("nothing")).unwrap();
    assert_eq!(wiped, Wiped::default());
}

#[test]
fn wiping_twice_finds_nothing_the_second_time() {
    let dir = tempfile::tempdir().unwrap();
    chat_folder(dir.path(), "one_1", &[("state.json", 1)]);
    wipe_archive(dir.path()).unwrap();
    assert_eq!(wipe_archive(dir.path()).unwrap(), Wiped::default());
}

#[cfg(unix)]
#[test]
fn a_link_to_a_folder_outside_is_neither_entered_nor_followed() {
    let outside = tempfile::tempdir().unwrap();
    fs::write(outside.path().join("precious.txt"), "keep").unwrap();
    let dir = tempfile::tempdir().unwrap();
    chat_folder(dir.path(), "one_1", &[("state.json", 1)]);
    std::os::unix::fs::symlink(outside.path(), dir.path().join("link_3")).unwrap();
    std::os::unix::fs::symlink(outside.path(), dir.path().join("one_1").join("inner")).unwrap();
    let wiped = wipe_archive(dir.path()).unwrap();
    assert_eq!(wiped.chats, 1);
    assert!(outside.path().join("precious.txt").exists());
    assert!(dir.path().join("link_3").exists());
}

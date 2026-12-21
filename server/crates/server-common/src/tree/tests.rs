use super::*;

#[test]
fn a_missing_path_is_an_empty_tree() {
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(
        tree_stats(&dir.path().join("nothing")).unwrap(),
        TreeStats::default()
    );
}

#[test]
fn files_and_bytes_are_added_up_through_nested_folders() {
    let dir = tempfile::tempdir().unwrap();
    fs::create_dir_all(dir.path().join("a/b")).unwrap();
    fs::write(dir.path().join("one.bin"), [0u8; 10]).unwrap();
    fs::write(dir.path().join("a/two.bin"), [0u8; 20]).unwrap();
    fs::write(dir.path().join("a/b/three.bin"), [0u8; 5]).unwrap();
    assert_eq!(
        tree_stats(dir.path()).unwrap(),
        TreeStats {
            files: 3,
            bytes: 35
        }
    );
}

#[test]
fn an_empty_folder_holds_nothing() {
    let dir = tempfile::tempdir().unwrap();
    fs::create_dir(dir.path().join("empty")).unwrap();
    assert_eq!(tree_stats(dir.path()).unwrap(), TreeStats::default());
}

#[cfg(unix)]
#[test]
fn a_link_is_not_followed() {
    let outside = tempfile::tempdir().unwrap();
    fs::write(outside.path().join("big.bin"), [0u8; 1000]).unwrap();
    let dir = tempfile::tempdir().unwrap();
    std::os::unix::fs::symlink(outside.path(), dir.path().join("link")).unwrap();
    assert_eq!(
        tree_stats(dir.path()).unwrap(),
        TreeStats { files: 1, bytes: 0 }
    );
}

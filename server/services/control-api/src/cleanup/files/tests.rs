use super::*;

fn fill(root: &Path) {
    fs::create_dir_all(root.join("2026-12-01T03-00-00Z")).unwrap();
    fs::write(root.join("2026-12-01T03-00-00Z/a.zip"), [0u8; 100]).unwrap();
    fs::create_dir_all(root.join("2026-12-02T03-00-00Z.partial")).unwrap();
    fs::write(root.join("2026-12-02T03-00-00Z.partial/b.zip"), [0u8; 50]).unwrap();
    fs::write(root.join("loose.dump"), [0u8; 7]).unwrap();
}

#[test]
fn a_missing_folder_is_empty() {
    let dir = tempfile::tempdir().unwrap();
    let nothing = dir.path().join("nothing");
    assert_eq!(measure(&nothing).unwrap(), Counts::default());
    assert_eq!(empty(&nothing).unwrap(), Counts::default());
    assert!(!nothing.exists());
}

#[test]
fn measuring_counts_each_entry_and_every_byte_below_it() {
    let dir = tempfile::tempdir().unwrap();
    fill(dir.path());
    assert_eq!(
        measure(dir.path()).unwrap(),
        Counts {
            items: 3,
            bytes: 157
        }
    );
}

#[test]
fn emptying_removes_the_entries_and_keeps_the_folder() {
    let dir = tempfile::tempdir().unwrap();
    fill(dir.path());
    let removed = empty(dir.path()).unwrap();
    assert_eq!(
        removed,
        Counts {
            items: 3,
            bytes: 157
        }
    );
    assert!(dir.path().is_dir());
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
    assert_eq!(empty(dir.path()).unwrap(), Counts::default());
}

#[cfg(unix)]
#[test]
fn a_link_is_removed_without_touching_what_it_points_to() {
    let outside = tempfile::tempdir().unwrap();
    fs::write(outside.path().join("precious.txt"), "keep").unwrap();
    let dir = tempfile::tempdir().unwrap();
    std::os::unix::fs::symlink(outside.path(), dir.path().join("link")).unwrap();
    let removed = empty(dir.path()).unwrap();
    assert_eq!(removed.items, 1);
    assert!(!dir.path().join("link").exists());
    assert!(outside.path().join("precious.txt").exists());
}

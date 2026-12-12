use std::cell::Cell;
use std::fs;
use std::io;
use std::path::Path;

use super::*;

fn temp_names(folder: &Path) -> Vec<String> {
    fs::read_dir(folder)
        .expect("a readable folder")
        .map(|entry| {
            entry
                .expect("an entry")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .filter(|name| name.ends_with(".tmp"))
        .collect()
}

#[test]
fn atomic_write_creates_and_replaces_a_file_and_leaves_no_temporary_file() {
    let dir = tempfile::tempdir().expect("tempdir");
    let target = dir.path().join("state.json");
    atomic_write(&target, b"one").expect("first write");
    atomic_write(&target, b"two").expect("second write");
    assert_eq!(fs::read(&target).expect("read"), b"two");
    assert!(temp_names(dir.path()).is_empty());
}

#[test]
fn a_failed_write_keeps_the_old_file_and_removes_the_temporary_one() {
    let dir = tempfile::tempdir().expect("tempdir");
    let target = dir.path().join("state.json");
    atomic_write(&target, b"old").expect("first write");

    let failing = FailingFs::fail_once_at(1);
    assert!(atomic_write_with(&failing, &target, b"new").is_err());
    assert_eq!(fs::read(&target).expect("read"), b"old");
    assert!(temp_names(dir.path()).is_empty());
}

#[test]
fn a_failed_rename_keeps_the_old_file_and_removes_the_temporary_one() {
    let dir = tempfile::tempdir().expect("tempdir");
    let target = dir.path().join("state.json");
    atomic_write(&target, b"old").expect("first write");

    let failing = FailingFs::fail_once_at(2);
    assert!(atomic_write_with(&failing, &target, b"new").is_err());
    assert_eq!(fs::read(&target).expect("read"), b"old");
    assert!(temp_names(dir.path()).is_empty());
}

#[test]
fn a_crash_after_the_temporary_file_leaves_the_old_file_and_a_stale_temporary() {
    let dir = tempfile::tempdir().expect("tempdir");
    let target = dir.path().join("state.json");
    atomic_write(&target, b"old").expect("first write");

    let crashing = FailingFs::crash_at(2);
    assert!(atomic_write_with(&crashing, &target, b"new").is_err());
    assert_eq!(fs::read(&target).expect("read"), b"old");
    assert_eq!(temp_names(dir.path()).len(), 1);
}

#[test]
fn the_temporary_file_is_hidden_and_beside_the_target() {
    let dir = tempfile::tempdir().expect("tempdir");
    let target = dir.path().join("2026-11_001.jsonl");
    let crashing = FailingFs::crash_at(2);
    let _ = atomic_write_with(&crashing, &target, b"x");
    let names = temp_names(dir.path());
    assert_eq!(names.len(), 1);
    assert!(names[0].starts_with(".2026-11_001.jsonl."), "{}", names[0]);
}

#[test]
fn failing_fs_counts_writing_calls_and_fails_only_the_chosen_one() {
    let dir = tempfile::tempdir().expect("tempdir");
    let failing = FailingFs::fail_once_at(2);
    let path = dir.path().join("a");
    failing.append(&path, b"1").expect("first call");
    assert!(failing.append(&path, b"2").is_err());
    failing.append(&path, b"3").expect("third call");
    assert_eq!(failing.calls(), 3);
    assert_eq!(fs::read(&path).expect("read"), b"13");
}

#[test]
fn append_line_creates_the_folder_and_appends() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("chat").join("part.jsonl");
    append_line(&path, b"a\n").expect("first");
    append_line(&path, b"b\n").expect("second");
    assert_eq!(fs::read(&path).expect("read"), b"a\nb\n");
}

#[test]
fn unlink_reports_a_missing_file_unless_told_to_ignore_it() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("gone");
    assert!(unlink_file(&path, false).is_err());
    unlink_file(&path, true).expect("a missing file is fine when allowed");
    fs::write(&path, b"x").expect("write");
    unlink_file(&path, false).expect("remove");
    assert!(!path.exists());
}

#[test]
fn replace_file_moves_over_an_existing_target() {
    let dir = tempfile::tempdir().expect("tempdir");
    let (source, target) = (dir.path().join("s"), dir.path().join("t"));
    fs::write(&source, b"new").expect("write");
    fs::write(&target, b"old").expect("write");
    replace_file(&source, &target).expect("replace");
    assert_eq!(fs::read(&target).expect("read"), b"new");
    assert!(!source.exists());
}

#[test]
fn retry_stops_after_the_delays_and_only_for_retryable_errors() {
    let calls = Cell::new(0);
    let outcome: io::Result<()> = retry(
        &[0, 0, 0],
        |_| true,
        || {
            calls.set(calls.get() + 1);
            Err(io::Error::other("busy"))
        },
    );
    assert!(outcome.is_err());
    assert_eq!(calls.get(), 4);

    calls.set(0);
    let outcome: io::Result<()> = retry(
        &[0, 0, 0],
        |_| false,
        || {
            calls.set(calls.get() + 1);
            Err(io::Error::other("fatal"))
        },
    );
    assert!(outcome.is_err());
    assert_eq!(calls.get(), 1);

    calls.set(0);
    let outcome = retry(
        &[0, 0, 0],
        |_| true,
        || {
            calls.set(calls.get() + 1);
            if calls.get() < 3 {
                Err(io::Error::other("busy"))
            } else {
                Ok(7)
            }
        },
    );
    assert_eq!(outcome.expect("succeeds on the third try"), 7);
}

#[cfg(not(windows))]
#[test]
fn nothing_is_a_sharing_violation_off_windows() {
    assert!(!is_sharing_violation(&io::Error::from_raw_os_error(5)));
    assert!(!is_sharing_violation(&io::Error::from_raw_os_error(32)));
}

#[cfg(windows)]
#[test]
fn rename_retries_on_a_sharing_violation() {
    use std::os::windows::fs::OpenOptionsExt;

    let dir = tempfile::tempdir().expect("tempdir");
    let target = dir.path().join("state.json");
    fs::write(&target, b"old").expect("write");
    let holder = fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(&target)
        .expect("an exclusive handle");
    let release = thread::spawn(move || {
        thread::sleep(Duration::from_millis(150));
        drop(holder);
    });
    atomic_write(&target, b"new").expect("the write outlasts the holder");
    release.join().expect("holder thread");
    assert_eq!(fs::read(&target).expect("read"), b"new");
    assert!(temp_names(dir.path()).is_empty());
}

#[cfg(windows)]
#[test]
fn a_file_that_stays_locked_fails_after_bounded_retries() {
    use std::os::windows::fs::OpenOptionsExt;

    let dir = tempfile::tempdir().expect("tempdir");
    let target = dir.path().join("state.json");
    fs::write(&target, b"old").expect("write");
    let _holder = fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(&target)
        .expect("an exclusive handle");
    assert!(unlink_file(&target, false).is_err());
}

fn walked(root: &Path) -> Vec<String> {
    walk_files(root, |_| false)
        .map(|entry| {
            let entry = entry.expect("a readable tree");
            entry
                .path
                .strip_prefix(root)
                .expect("under the root")
                .to_string_lossy()
                .replace('\\', "/")
        })
        .collect()
}

#[test]
fn walk_files_lists_files_of_every_depth_in_name_order() {
    let dir = tempfile::tempdir().expect("tempdir");
    fs::create_dir_all(dir.path().join("a/b")).expect("dirs");
    fs::write(dir.path().join("z.txt"), b"").expect("file");
    fs::write(dir.path().join("a/one"), b"").expect("file");
    fs::write(dir.path().join("a/b/two"), b"").expect("file");
    let mut names = walked(dir.path());
    names.sort();
    assert_eq!(names, ["a/b/two", "a/one", "z.txt"]);
}

#[test]
fn walk_files_skips_the_folders_it_is_told_to_skip() {
    let dir = tempfile::tempdir().expect("tempdir");
    fs::create_dir_all(dir.path().join("media")).expect("dirs");
    fs::write(dir.path().join("media/x.jpg"), b"").expect("file");
    fs::write(dir.path().join("a.jsonl"), b"").expect("file");
    let names: Vec<_> = walk_files(dir.path(), |path| path.ends_with("media"))
        .map(|entry| entry.expect("entry").path)
        .collect();
    assert_eq!(names, [dir.path().join("a.jsonl")]);
}

#[test]
fn walk_files_of_a_missing_root_reports_an_error_and_ends() {
    let dir = tempfile::tempdir().expect("tempdir");
    let results: Vec<_> = walk_files(&dir.path().join("nope"), |_| false).collect();
    assert_eq!(results.len(), 1);
    assert!(results[0].is_err());
}

#[cfg(unix)]
#[test]
fn walk_files_yields_a_link_to_a_folder_and_never_enters_it() {
    let dir = tempfile::tempdir().expect("tempdir");
    let outside = tempfile::tempdir().expect("tempdir");
    fs::write(outside.path().join("secret"), b"").expect("file");
    std::os::unix::fs::symlink(outside.path(), dir.path().join("link")).expect("symlink");
    let entries: Vec<_> = walk_files(dir.path(), |_| false)
        .map(|entry| entry.expect("entry"))
        .collect();
    assert_eq!(entries.len(), 1);
    assert!(entries[0].file_type.is_symlink());
}

#[cfg(windows)]
#[test]
fn walk_files_never_enters_a_junction() {
    let dir = tempfile::tempdir().expect("tempdir");
    let outside = tempfile::tempdir().expect("tempdir");
    fs::write(outside.path().join("secret"), b"").expect("file");
    let junction = dir.path().join("junction");
    let made = std::process::Command::new("cmd")
        .args(["/C", "mklink", "/J"])
        .arg(&junction)
        .arg(outside.path())
        .output();
    if !made.is_ok_and(|output| output.status.success()) {
        return;
    }
    let entries: Vec<_> = walk_files(dir.path(), |_| false)
        .map(|entry| entry.expect("entry"))
        .collect();
    assert!(entries.iter().all(|entry| !entry.path.ends_with("secret")));
}

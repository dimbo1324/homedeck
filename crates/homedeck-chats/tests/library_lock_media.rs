//! The chat library, the archive lock, and the names of media files.

use std::collections::BTreeSet;
use std::fs;

use homedeck_chats::ChatsError;
use homedeck_chats::library::{
    LibraryWatcher, add_entry, load_library, parse_library, remove_entry, rename, set_enabled,
};
use homedeck_chats::lock::ArchiveLock;
use homedeck_chats::media_files::{
    delete_media, mark_downloaded, media_msg_id, safe_suffix, unique_media_path,
};

const HAND_WRITTEN: &str = "# my chats\n\n[[chat]]  # the first\nref = \"@example_group\"   # by name\n\n# a private one\n[[chat]]\nref = 't.me/+AbCdEfGh123'\nenabled = true # keep\n# the end\n";

#[test]
fn library_rejects_unknown_keys_with_the_entry_number() {
    let text = "[[chat]]\nref = \"@one\"\n[[chat]]\nref = \"@two\"\nnmae = \"x\"\n";
    let error = parse_library(text).expect_err("an unknown key").to_string();
    assert_eq!(error, "chat entry #2 (@two): unknown key(s) nmae");
    for (text, expected) in [
        (
            "[[chat]]\n",
            "chat entry #1: 'ref' must be a non-empty string",
        ),
        (
            "[[chat]]\nref = \"@one\"\nenabled = 1\n",
            "chat entry #1 (@one): 'enabled' must be true or false",
        ),
        (
            "[[chat]]\nref = \"@one\"\n[[chat]]\nref = \"t.me/ONE?x=1\"\n",
            "chat entry #2: duplicate ref 't.me/ONE?x=1'",
        ),
        ("other = 1\n", "unknown top-level key(s) other"),
    ] {
        assert_eq!(parse_library(text).expect_err(text).to_string(), expected);
    }
}

#[test]
fn no_library_message_shows_an_invite_hash() {
    let secret = "AbCdEfGh123";
    for text in [
        format!("[[chat]]\nref = \"t.me/+{secret}\"\nbad = 1\n"),
        format!("[[chat]]\nref = \"t.me/+{secret}\n"),
        format!("[[chat]]\nref = \"t.me/+{secret}\"\n[[chat]]\nref = \"t.me/joinchat/{secret}\"\n"),
    ] {
        let error = parse_library(&text).expect_err("broken").to_string();
        assert!(!error.contains("AbCd"), "{error}");
    }
    let library = parse_library(&format!("[[chat]]\nref = \"t.me/+{secret}\"\n")).expect("valid");
    assert!(!format!("{library:?}").contains("AbCd"));
}

#[test]
fn library_edit_keeps_comments_and_formatting() {
    for newline in ["\n", "\r\n"] {
        let home = tempfile::tempdir().expect("home");
        let path = home.path().join("chats.toml");
        let original = HAND_WRITTEN.replace('\n', newline);
        fs::write(&path, &original).expect("write");
        let read = || {
            fs::read_to_string(&path)
                .expect("read")
                .replace("\r\n", "\n")
        };

        set_enabled(&path, "t.me/+AbCdEfGh123", false).expect("disabled");
        assert_eq!(
            read(),
            HAND_WRITTEN.replace("enabled = true # keep", "enabled = false # keep")
        );
        set_enabled(&path, "t.me/+AbCdEfGh123", true).expect("enabled");
        assert_eq!(fs::read_to_string(&path).expect("read"), original);

        set_enabled(&path, "https://t.me/EXAMPLE_GROUP", false).expect("by another spelling");
        rename(&path, "@example_group", "Banks \"and\" more").expect("renamed");
        add_entry(&path, "-1001234567890", Some("New")).expect("added");
        let text = read();
        for kept in [
            "# my chats\n",
            "# the first\n",
            "# by name\n",
            "# a private one\n",
            "# the end\n",
        ] {
            assert!(text.contains(kept), "{kept} is gone from {text}");
        }
        assert!(
            text.ends_with("# the end\n\n[[chat]]\nref = \"-1001234567890\"\nname = \"New\"\n")
        );
        let whole = fs::read_to_string(&path).expect("read");
        assert_eq!(whole.matches('\n').count(), whole.matches(newline).count());

        let library = load_library(&path).expect("valid");
        assert_eq!(library.entries.len(), 3);
        let first = &library.entries[0];
        assert_eq!(first.name.as_deref(), Some("Banks \"and\" more"));
        assert!(!first.enabled);
        assert_eq!(library.find("banks \"AND\" more"), Some(first));
    }
}

#[test]
fn removing_an_entry_drops_its_block_and_keeps_the_rest_of_the_file() {
    for newline in ["\n", "\r\n"] {
        let home = tempfile::tempdir().expect("home");
        let path = home.path().join("chats.toml");
        fs::write(&path, HAND_WRITTEN.replace('\n', newline)).expect("write");
        remove_entry(&path, "@example_group").expect("removed");
        let text = fs::read_to_string(&path)
            .expect("read")
            .replace("\r\n", "\n");
        assert!(!text.contains("@example_group"), "{text}");
        assert!(text.contains("t.me/+AbCdEfGh123"), "{text}");
        assert!(text.contains("# a private one"), "{text}");
        assert!(text.contains("# the end"), "{text}");
        let library = load_library(&path).expect("valid");
        assert_eq!(library.entries.len(), 1);
        assert!(remove_entry(&path, "@example_group").is_err());
    }
}

#[test]
fn a_refused_edit_leaves_the_file_as_it_was() {
    let home = tempfile::tempdir().expect("home");
    let path = home.path().join("chats.toml");
    for (text, reference) in [
        (HAND_WRITTEN, "t.me/example_group"),
        ("chat = [{ref = \"@one\"}]\n", "@two"),
        ("[[chat]]\nref = \n", "@two"),
    ] {
        fs::write(&path, text).expect("write");
        assert!(add_entry(&path, reference, None).is_err(), "{text}");
        assert_eq!(fs::read_to_string(&path).expect("read"), text);
    }
    assert!(set_enabled(&path, "@nobody", true).is_err());
    assert_eq!(fs::read_dir(home.path()).expect("list").count(), 1);
}

#[test]
fn the_first_entry_creates_the_file() {
    let home = tempfile::tempdir().expect("home");
    let path = home.path().join("settings/chats.toml");
    add_entry(&path, "@example_group", None).expect("added");
    assert_eq!(
        fs::read_to_string(&path).expect("read"),
        "[[chat]]\nref = \"@example_group\"\n"
    );
}

#[test]
fn the_watcher_reports_changes_and_keeps_the_last_good_entries() {
    let home = tempfile::tempdir().expect("home");
    let path = home.path().join("chats.toml");
    fs::write(&path, "[[chat]]\nref = \"@one\"\n").expect("write");
    let mut watcher = LibraryWatcher::open(&path).expect("open");
    assert!(watcher.check().is_none());

    fs::write(
        &path,
        "[[chat]]\nref = \"@one\"\nenabled = false\n[[chat]]\nref = \"@two\"\n",
    )
    .expect("write");
    let change = watcher.check().expect("a change");
    assert_eq!(change.disabled[0].reference, "@one");
    assert_eq!(change.added[0].reference, "@two");
    assert!(change.removed.is_empty());

    fs::write(&path, "[[chat]").expect("write");
    assert!(watcher.check().is_none());
    assert!(watcher.last_error().is_some());
    fs::remove_file(&path).expect("remove");
    assert!(watcher.check().is_none());
    assert_eq!(watcher.current().entries.len(), 2);
}

#[test]
fn the_archive_lock_cannot_be_taken_twice() {
    let home = tempfile::tempdir().expect("home");
    let _held = ArchiveLock::acquire(home.path()).expect("free");
    assert!(matches!(
        ArchiveLock::acquire(home.path()),
        Err(ChatsError::Locked { .. })
    ));
}

#[test]
fn the_archive_lock_is_released_when_dropped() {
    let home = tempfile::tempdir().expect("home");
    drop(ArchiveLock::acquire(home.path()).expect("free"));
    assert!(ArchiveLock::acquire(home.path()).is_ok());
}

#[test]
fn an_executable_extension_gets_bin_appended() {
    for (suffix, media_type) in [
        (".exe", "document"),
        (".lnk", "document"),
        (".HTA", "document"),
        (".pdf", "photo"),
        (".svg", "document"),
        (".mp3", "video"),
        (".jpg", "something_new"),
    ] {
        assert_eq!(safe_suffix(suffix, media_type), format!("{suffix}.bin"));
    }
}

#[test]
fn a_safe_extension_for_its_media_type_is_kept() {
    for (suffix, media_type) in [
        (".jpg", "photo"),
        (".JPG", "photo"),
        (".tgs", "sticker"),
        (".ogg", "voice"),
        (".mp4", "video_note"),
        (".pdf", "document"),
        (".webp", "document"),
        (".bin", "photo"),
        ("", "document"),
    ] {
        assert_eq!(safe_suffix(suffix, media_type), suffix);
    }
}

#[test]
fn media_names_start_with_the_message_id_and_are_deleted_by_it() {
    assert_eq!(media_msg_id("12345_2.jpg"), Some(12345));
    assert_eq!(media_msg_id("cover.jpg"), None);
    assert_eq!(media_msg_id(".jpg"), None);
    let home = tempfile::tempdir().expect("home");
    let month = home.path().join("media/2026-11");
    fs::create_dir_all(&month).expect("create");
    for _ in 0..2 {
        let path = unique_media_path(&month, 7, ".exe", "document");
        fs::write(path, b"x").expect("write");
    }
    fs::write(month.join("70.jpg"), b"x").expect("write");
    fs::write(month.join("note.txt"), b"x").expect("write");
    let names = || -> Vec<String> {
        let mut names: Vec<_> = fs::read_dir(&month)
            .expect("list")
            .map(|entry| {
                entry
                    .expect("entry")
                    .file_name()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect();
        names.sort();
        names
    };
    assert_eq!(names(), ["7.exe.bin", "70.jpg", "7_1.exe.bin", "note.txt"]);
    let kept = delete_media(home.path(), "2026-11", &BTreeSet::from([7])).expect("deleted");
    assert!(kept.is_empty());
    assert_eq!(names(), ["70.jpg", "note.txt"]);
}

#[cfg(windows)]
#[test]
fn mark_of_the_web_is_written_on_ntfs() {
    let home = tempfile::tempdir().expect("home");
    let path = home.path().join("7.pdf");
    fs::write(&path, b"paper").expect("write");
    mark_downloaded(&path).expect("marked");
    let stream = format!("{}:Zone.Identifier", path.display());
    assert_eq!(
        fs::read(stream).expect("the stream"),
        b"[ZoneTransfer]\r\nZoneId=3\r\n"
    );
    assert_eq!(fs::read(&path).expect("read"), b"paper");
}

#[cfg(not(windows))]
#[test]
fn marking_a_download_does_nothing_outside_windows() {
    let home = tempfile::tempdir().expect("home");
    let path = home.path().join("7.pdf");
    fs::write(&path, b"paper").expect("write");
    mark_downloaded(&path).expect("nothing to do");
    assert_eq!(fs::read_dir(home.path()).expect("list").count(), 1);
}

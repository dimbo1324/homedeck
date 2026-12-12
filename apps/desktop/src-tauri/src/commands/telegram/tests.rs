use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use homedeck_chats::archive_settings::{self, ArchiveSettings, demo_root};
use homedeck_chats::lock::ArchiveLock;
use homedeck_chats::{UtcSeconds, demo};

use super::archive::{check, checked_archive_folder, export_json, set_archive, status};
use super::link::{checked_link, open_with};
use crate::commands::knowledge::{EmitIndex, KnowledgeHost, Places};
use crate::dto::TelegramArchiveChoice;

fn places(dir: &Path) -> Places {
    Places {
        settings_dir: dir.join("settings"),
        data_dir: dir.join("data"),
        desktop: Some(dir.join("desktop")),
    }
}

fn quiet() -> EmitIndex {
    Arc::new(|_| {})
}

fn host() -> KnowledgeHost {
    KnowledgeHost::with_interval(Duration::from_millis(40))
}

fn real_archive(root: &Path) {
    demo::write_demo_archive(root, UtcSeconds(homedeck_core::time::unix_timestamp_now()))
        .expect("archive");
}

fn tree(root: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut files = BTreeMap::new();
    let mut folders = vec![root.to_path_buf()];
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(&folder).expect("list") {
            let path = entry.expect("entry").path();
            if path.is_dir() {
                folders.push(path);
            } else {
                files.insert(path.clone(), fs::read(&path).expect("read"));
            }
        }
    }
    files
}

#[test]
fn open_telegram_link_accepts_only_t_me_message_links() {
    for refused in [
        "javascript:alert(1)",
        "http://t.me/a_user/1",
        "https://t.me.evil.com/a_user/1",
        "https://evil.com/t.me/a_user/1",
        "file:///C:/x",
        "https://t.me@evil.com/a_user/1",
        "https://t.me:8443/a_user/1",
        "https://t.me/a_user/1?x=1",
        "https://t.me/a_user/1#frag",
        "https://t.me/a_user/1/",
        "https://t.me/a_user",
        "https://t.me/",
        "https://t.me/c/123",
        "https://t.me/c/12a/45",
        "https://t.me/c/123/45/6",
        "https://t.me/ab/1",
        "https://t.me/a_user/x",
        "https://t.me/a_user/ 1",
        "https://t.me/a%75ser/1",
        "https://T.ME/a_user/1",
        "HTTPS://t.me/a_user/1",
        " https://t.me/a_user/1",
        "https://t.me/a_user/1\n",
        "",
    ] {
        let error = checked_link(refused).expect_err(refused);
        assert_eq!(error.code, Some("bad_telegram_link"), "{refused:?}");
    }
    for accepted in [
        "https://t.me/example_user/1",
        "https://t.me/example_user/123456",
        "https://t.me/c/123/45",
        "https://t.me/c/1999000001/100",
    ] {
        assert_eq!(checked_link(accepted).expect(accepted), accepted);
    }
}

#[test]
fn a_refused_link_is_never_handed_to_the_opener_and_an_accepted_one_is() {
    let mut opened = Vec::new();
    let refused = open_with("https://evil.com/a_user/1", |url| {
        opened.push(url.to_string());
        Ok(())
    });
    assert!(refused.is_err() && opened.is_empty());
    open_with("https://t.me/example_user/5", |url| {
        opened.push(url.to_string());
        Ok(())
    })
    .expect("opened");
    assert_eq!(opened, ["https://t.me/example_user/5"]);
    let failed = open_with("https://t.me/example_user/5", |_| {
        Err("no browser".to_string())
    });
    assert!(failed.is_err());
}

#[test]
fn opening_the_demo_makes_it_reads_it_and_keeps_the_other_settings() {
    let dir = tempfile::tempdir().expect("tempdir");
    let places = places(dir.path());
    fs::create_dir_all(&places.settings_dir).expect("settings dir");
    fs::write(
        archive_settings::settings_path(&places.settings_dir),
        r#"{"api_id": 7, "collector": {"enabled": false}}"#,
    )
    .expect("write");
    let host = host();
    let shown = set_archive(&places, &host, quiet(), &TelegramArchiveChoice::Demo).expect("demo");
    assert!(shown.is_demo && shown.exists && !shown.cloud_synced);
    assert_eq!(shown.source, "demo");
    assert_eq!(shown.chats.len(), 3);
    assert!(shown.records > 300 && shown.bytes > 0 && shown.unreadable_chats == 0);
    for chat in &shown.chats {
        assert!(chat.oldest < chat.newest && chat.parts >= 1 && chat.floor_reason.is_none());
        assert_eq!(chat.phase, "live");
    }
    let text =
        fs::read_to_string(archive_settings::settings_path(&places.settings_dir)).expect("read");
    let saved: serde_json::Value = serde_json::from_str(&text).expect("json");
    assert_eq!(saved["api_id"], 7);
    assert_eq!(saved["use_demo"], true);
    assert!(host.is_running());
    host.stop(Duration::from_secs(5));

    let back =
        set_archive(&places, &host, quiet(), &TelegramArchiveChoice::Default).expect("default");
    assert!(!back.is_demo && !back.exists && back.chats.is_empty());
    assert_eq!(back.source, "default");
    assert!(
        !host.is_running(),
        "a folder that is not there is not indexed"
    );
}

#[test]
fn a_chosen_folder_is_checked_before_it_is_saved() {
    let dir = tempfile::tempdir().expect("tempdir");
    let places = places(dir.path());
    fs::create_dir_all(demo_root(&places.data_dir)).expect("data");
    let archive = dir.path().join("archive");
    real_archive(&archive);
    let empty = dir.path().join("empty");
    fs::create_dir_all(&empty).expect("empty");
    let file = dir.path().join("file.txt");
    fs::write(&file, "x").expect("file");

    let code = |path: &str| {
        checked_archive_folder(path, &places)
            .expect_err(path)
            .code
            .unwrap_or("none")
    };
    assert_eq!(code("relative/archive"), "not_absolute");
    assert_eq!(code(""), "not_absolute");
    assert_eq!(
        code(&dir.path().join("missing").to_string_lossy()),
        "not_found"
    );
    assert_eq!(code(&file.to_string_lossy()), "not_a_folder");
    assert_eq!(code(&empty.to_string_lossy()), "not_an_archive");
    assert_eq!(code(&places.data_dir.to_string_lossy()), "not_an_archive");
    assert_eq!(
        code(&demo_root(&places.data_dir).to_string_lossy()),
        "not_an_archive",
        "homedeck's own folders are not a place for an archive of the person's choosing"
    );
    let chosen = checked_archive_folder(&archive.to_string_lossy(), &places).expect("archive");
    assert!(chosen.ends_with("archive"));
    assert!(
        !archive_settings::settings_path(&places.settings_dir).exists(),
        "checking saves nothing"
    );

    let host = host();
    let shown = set_archive(
        &places,
        &host,
        quiet(),
        &TelegramArchiveChoice::Path {
            path: archive.to_string_lossy().into_owned(),
        },
    )
    .expect("set");
    assert_eq!(shown.source, "setting");
    assert!(!shown.is_demo && shown.chats.len() == 3);
    let saved = archive_settings::load(&places.settings_dir).expect("load");
    assert!(
        !saved.use_demo
            && saved
                .archive_root
                .is_some_and(|root| root.ends_with("archive"))
    );
    host.stop(Duration::from_secs(5));
}

#[cfg(unix)]
#[test]
fn a_link_to_a_folder_is_refused() {
    let dir = tempfile::tempdir().expect("tempdir");
    let places = places(dir.path());
    let archive = dir.path().join("archive");
    real_archive(&archive);
    let link = dir.path().join("link");
    std::os::unix::fs::symlink(&archive, &link).expect("symlink");
    let error = checked_archive_folder(&link.to_string_lossy(), &places).expect_err("link");
    assert_eq!(error.code, Some("root_is_link"));
}

#[test]
fn a_settings_file_that_does_not_parse_blocks_a_change_and_stays_as_it_was() {
    let dir = tempfile::tempdir().expect("tempdir");
    let places = places(dir.path());
    fs::create_dir_all(&places.settings_dir).expect("settings dir");
    let path = archive_settings::settings_path(&places.settings_dir);
    fs::write(&path, "{ not json").expect("write");
    let host = host();
    let error =
        set_archive(&places, &host, quiet(), &TelegramArchiveChoice::Demo).expect_err("refused");
    assert_eq!(error.code, Some("telegram_settings_unreadable"));
    assert_eq!(fs::read_to_string(&path).expect("read"), "{ not json");
    assert!(
        !demo_root(&places.data_dir).exists(),
        "nothing was made either"
    );
    assert!(status(&places, &host, quiet()).is_err());
}

#[test]
fn the_check_and_the_status_change_nothing_in_the_archive() {
    let dir = tempfile::tempdir().expect("tempdir");
    let places = places(dir.path());
    let archive = dir.path().join("archive");
    real_archive(&archive);
    archive_settings::save(
        &places.settings_dir,
        &ArchiveSettings {
            archive_root: Some(archive.clone()),
            use_demo: false,
        },
    )
    .expect("settings");
    let before = tree(&archive);
    let host = host();
    let shown = status(&places, &host, quiet()).expect("status");
    assert_eq!(shown.chats.len(), 3);
    let issues = check(&places).expect("check");
    assert!(
        issues.iter().all(|issue| issue.severity != "error"),
        "{issues:?}"
    );
    std::thread::sleep(Duration::from_millis(300));
    host.stop(Duration::from_secs(5));
    assert_eq!(tree(&archive), before, "bytes and files are as they were");
}

#[test]
fn the_check_reports_a_damaged_chat() {
    let dir = tempfile::tempdir().expect("tempdir");
    let places = places(dir.path());
    let archive = dir.path().join("archive");
    real_archive(&archive);
    archive_settings::save(
        &places.settings_dir,
        &ArchiveSettings {
            archive_root: Some(archive.clone()),
            use_demo: false,
        },
    )
    .expect("settings");
    let folder = homedeck_chats::layout::iter_chat_folders(&archive)
        .expect("folders")
        .remove(0);
    let part = homedeck_chats::layout::list_parts(&folder)
        .expect("parts")
        .remove(0);
    fs::remove_file(part).expect("remove a part");
    let issues = check(&places).expect("check");
    assert!(
        issues.iter().any(|issue| issue.severity == "error"),
        "{issues:?}"
    );
}

#[test]
fn an_export_writes_only_into_exports_and_hides_names_unless_asked() {
    let dir = tempfile::tempdir().expect("tempdir");
    let places = places(dir.path());
    let archive = dir.path().join("archive");
    real_archive(&archive);
    archive_settings::save(
        &places.settings_dir,
        &ArchiveSettings {
            archive_root: Some(archive.clone()),
            use_demo: false,
        },
    )
    .expect("settings");
    let before = tree(&archive);
    let chat = -1_001_999_000_001;

    let plain = export_json(&places, chat, false).expect("export");
    assert!(plain.records > 100);
    let text = fs::read_to_string(&plain.path).expect("file");
    assert!(!text.contains("Alice Demo") && !text.contains("sender_name\":\"A"));
    assert!(plain.path.contains("_exports"), "{}", plain.path);

    let named = export_json(&places, chat, true).expect("export");
    assert!(
        fs::read_to_string(&named.path)
            .expect("file")
            .contains("Alice Demo")
    );

    let after = tree(&archive);
    for (path, bytes) in &before {
        assert_eq!(
            after.get(path),
            Some(bytes),
            "{} is untouched",
            path.display()
        );
    }
    for path in after.keys().filter(|path| !before.contains_key(*path)) {
        let relative = path.strip_prefix(&archive).expect("inside");
        let first = relative
            .components()
            .next()
            .expect("component")
            .as_os_str()
            .to_string_lossy()
            .into_owned();
        assert!(
            first == "_exports" || first == "_homedeck.lock",
            "{}",
            path.display()
        );
    }
}

#[test]
fn an_export_refuses_a_busy_archive_and_a_chat_that_is_not_there() {
    let dir = tempfile::tempdir().expect("tempdir");
    let places = places(dir.path());
    let archive = dir.path().join("archive");
    real_archive(&archive);
    archive_settings::save(
        &places.settings_dir,
        &ArchiveSettings {
            archive_root: Some(archive.clone()),
            use_demo: false,
        },
    )
    .expect("settings");
    let unknown = export_json(&places, 12345, false).expect_err("no such chat");
    assert_eq!(unknown.code, Some("unknown_chat"));
    let held = ArchiveLock::acquire(&archive).expect("lock");
    let busy = export_json(&places, -1_001_999_000_001, false).expect_err("busy");
    assert_eq!(busy.code, Some("archive_locked"));
    drop(held);
    assert!(
        !archive.join("_exports").exists(),
        "a refused export writes nothing"
    );
    assert!(export_json(&places, -1_001_999_000_001, false).is_ok());
}

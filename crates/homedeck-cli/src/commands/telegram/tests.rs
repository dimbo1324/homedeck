use std::path::PathBuf;

use homedeck_chats::archive_settings;
use homedeck_chats::library;
use homedeck_core::AppPaths;
use homedeck_telegram::{BackfillView, ChatStatus, LibraryResolution, RunState, ServiceStatus};

use super::account::{StatusReport, login_problem};
use super::collect::caught_up;
use super::*;

fn library_with(text: &str) -> (tempfile::TempDir, PathBuf) {
    let home = tempfile::tempdir().expect("home");
    let path = home.path().join("settings/telegram/chats.toml");
    std::fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
    std::fs::write(&path, text).expect("write");
    (home, path)
}

#[test]
fn library_lines_never_show_a_full_invite_hash() {
    let (_home, path) = library_with(
        "[[chat]]\nref = \"t.me/+AbCdEfGh123456\"\nname = \"Hidden\"\n[[chat]]\nref = \"@open\"\nenabled = false\n",
    );
    let lines = library_lines(&library::load_library(&path).expect("valid"));
    for line in &lines {
        assert!(!line.reference.contains("AbCdEfGh123456"), "{line:?}");
    }
    assert_eq!(lines.len(), 2);
    assert!(lines[0].enabled);
    assert!(!lines[1].enabled);
}

#[test]
fn every_login_problem_becomes_a_sentence_and_only_flood_wait_names_a_delay() {
    assert!(
        login_problem("wrong_code", None)
            .to_string()
            .contains("code")
    );
    assert!(
        login_problem("flood_wait", Some(42))
            .to_string()
            .contains("42")
    );
    assert!(
        !login_problem("wrong_password", None)
            .to_string()
            .contains("42")
    );
}

#[test]
fn a_report_of_the_collector_carries_no_secret() {
    let report = StatusReport {
        api_id: Some(12345),
        api_hash_stored: true,
        session_present: true,
        collection_enabled: true,
        archive: "/home/person/atlas".to_string(),
        archive_kind: "setting",
        library: Vec::new(),
    };
    let json = serde_json::to_value(&report).expect("json");
    let object = json.as_object().expect("object");
    let mut keys: Vec<&str> = object.keys().map(String::as_str).collect();
    keys.sort_unstable();
    assert_eq!(
        keys,
        [
            "api_hash_stored",
            "api_id",
            "archive",
            "archive_kind",
            "collection_enabled",
            "library",
            "session_present",
        ]
    );
    assert!(object["api_hash_stored"].is_boolean());
}

#[test]
fn the_archive_flag_wins_and_a_missing_folder_is_refused() {
    let home = tempfile::tempdir().expect("home");
    let paths = AppPaths::for_root(home.path());
    let chosen = home.path().join("chosen");
    std::fs::create_dir_all(&chosen).expect("mkdir");
    let expected = homedeck_core::canonicalize_existing(&chosen).expect("canonical");
    let active = resolve_archive(&paths, Some(&chosen), false).expect("named");
    assert_eq!(active.root, expected);
    let missing = home.path().join("not-there");
    let error = resolve_archive(&paths, Some(&missing), true).expect_err("missing");
    assert!(error.to_string().contains("not-there") || error.to_string().contains("--archive"));
}

#[test]
fn the_demo_archive_is_refused_for_writing() {
    let home = tempfile::tempdir().expect("home");
    let paths = AppPaths::for_root(home.path());
    archive_settings::save(
        paths.settings_dir(),
        &archive_settings::ArchiveSettings {
            archive_root: None,
            use_demo: true,
        },
    )
    .expect("save");
    let error = resolve_archive(&paths, None, true).expect_err("demo");
    assert!(error.to_string().contains("demo"), "{error}");
}

#[test]
fn a_held_archive_is_reported_as_busy_rather_than_as_an_error() {
    let root = tempfile::tempdir().expect("root");
    let held = homedeck_chats::lock::ArchiveLock::acquire(root.path()).expect("first");
    assert!(lock_archive(root.path()).expect("no error").is_none());
    drop(held);
    assert!(lock_archive(root.path()).expect("no error").is_some());
}

fn chat(chat_id: i64, phase: &str) -> ChatStatus {
    ChatStatus {
        chat_id,
        title: String::new(),
        phase: phase.to_string(),
        last_id: 0,
        records: 0,
        newest_date: None,
        oldest_date: None,
        paused: false,
        error: None,
        last_contact_at: None,
        last_recheck_at: None,
        backfill: BackfillView::default(),
        possible_loss_since: None,
    }
}

fn status(chats: Vec<ChatStatus>, synced: bool) -> ServiceStatus {
    let mut status = ServiceStatus::empty(RunState::Running);
    status.chats = chats;
    status.library_synced = synced;
    status
}

#[test]
fn a_run_once_ends_when_every_chat_it_is_about_is_up_to_date() {
    let both = vec![chat(1, "live"), chat(2, "head_backfill")];
    assert!(!caught_up(&status(both.clone(), true), None));
    assert!(caught_up(&status(both.clone(), true), Some(1)));
    assert!(
        !caught_up(&status(both, false), Some(1)),
        "the library is not looked up yet"
    );
    let mut failing = chat(3, "catch_up");
    failing.error = Some("no_access".to_string());
    assert!(caught_up(
        &status(vec![failing, chat(4, "no_access")], true),
        None
    ));
}

#[test]
fn a_chat_not_on_disk_yet_is_found_through_its_library_lookup() {
    let root = tempfile::tempdir().expect("root");
    let library =
        library::parse_library("[[chat]]\nref = \"@fresh\"\nname = \"Fresh\"\n").expect("valid");
    let mut status = status(Vec::new(), true);
    status.library.push(LibraryResolution {
        reference: homedeck_chats::refs::display_ref("@fresh", true),
        status: "found",
        chat_id: Some(-1007),
    });
    assert_eq!(
        select_collected_chat(root.path(), &library, &status, "fresh").expect("found"),
        -1007
    );
    assert!(select_collected_chat(root.path(), &library, &status, "other").is_err());
}

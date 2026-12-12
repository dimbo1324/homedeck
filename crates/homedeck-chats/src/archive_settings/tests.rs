use std::fs;

use super::*;

fn dir() -> tempfile::TempDir {
    tempfile::tempdir().expect("tempdir")
}

fn text(settings_dir: &Path) -> String {
    fs::read_to_string(settings_path(settings_dir)).expect("read")
}

#[test]
fn a_missing_file_is_the_default_settings() {
    let dir = dir();
    assert_eq!(load(dir.path()).expect("load"), ArchiveSettings::default());
    assert!(
        !settings_path(dir.path()).exists(),
        "reading creates nothing"
    );
}

#[test]
fn what_is_saved_is_read_back() {
    let dir = dir();
    let settings = ArchiveSettings {
        archive_root: Some(PathBuf::from("/data/chats")),
        use_demo: true,
    };
    save(&dir.path().join("nested"), &settings).expect("save");
    assert_eq!(load(&dir.path().join("nested")).expect("load"), settings);
}

#[test]
fn a_null_or_blank_root_means_the_default_place() {
    let dir = dir();
    for body in [
        r#"{"archive_root": null}"#,
        r#"{"archive_root": "  "}"#,
        r#"{}"#,
    ] {
        fs::write(settings_path(dir.path()), body).expect("write");
        assert_eq!(load(dir.path()).expect(body), ArchiveSettings::default());
    }
}

#[test]
fn saving_keeps_every_other_key_whatever_its_shape() {
    let dir = dir();
    fs::write(
        settings_path(dir.path()),
        r#"{"schema": 1, "api_id": 42, "collector": {"enabled": false, "nested": [1, 2]}, "output": {"max_chunk_mb": 20}}"#,
    )
    .expect("write");
    save(
        dir.path(),
        &ArchiveSettings {
            archive_root: Some(PathBuf::from("/x")),
            use_demo: false,
        },
    )
    .expect("save");
    let value: Value = serde_json::from_str(&text(dir.path())).expect("json");
    assert_eq!(value["schema"], 1);
    assert_eq!(value["api_id"], 42);
    assert_eq!(value["collector"]["nested"], serde_json::json!([1, 2]));
    assert_eq!(value["output"]["max_chunk_mb"], 20);
    assert_eq!(value["archive_root"], "/x");
    assert_eq!(value["use_demo"], false);
}

#[test]
fn saving_none_writes_null_and_leaves_no_temporary_file() {
    let dir = dir();
    save(
        dir.path(),
        &ArchiveSettings {
            archive_root: Some(PathBuf::from("/x")),
            use_demo: true,
        },
    )
    .expect("save");
    save(dir.path(), &ArchiveSettings::default()).expect("save again");
    let value: Value = serde_json::from_str(&text(dir.path())).expect("json");
    assert_eq!(value["archive_root"], Value::Null);
    assert_eq!(value["use_demo"], false);
    let names: Vec<_> = fs::read_dir(dir.path())
        .expect("list")
        .map(|entry| entry.expect("entry").file_name())
        .collect();
    assert_eq!(names, [FILE_NAME]);
}

#[test]
fn a_file_that_does_not_parse_is_refused_and_never_overwritten() {
    let dir = dir();
    for broken in ["{not json", "[1, 2]", "\"text\"", ""] {
        fs::write(settings_path(dir.path()), broken).expect("write");
        assert!(
            matches!(load(dir.path()), Err(ChatsError::SettingsUnreadable { .. })),
            "{broken:?}"
        );
        let outcome = save(dir.path(), &ArchiveSettings::default());
        assert!(
            matches!(outcome, Err(ChatsError::SettingsUnreadable { .. })),
            "{broken:?}"
        );
        assert_eq!(text(dir.path()), broken, "the file stays as it was");
    }
}

#[test]
fn a_value_of_the_wrong_kind_is_an_error_on_load() {
    let dir = dir();
    for body in [r#"{"archive_root": 5}"#, r#"{"use_demo": "yes"}"#] {
        fs::write(settings_path(dir.path()), body).expect("write");
        assert!(load(dir.path()).is_err(), "{body}");
    }
}

#[test]
fn the_demo_wins_over_a_chosen_folder_and_the_default_comes_last() {
    let desktop = dir();
    let data = dir();
    let chosen = Some(PathBuf::from("/chosen"));
    let demo = active_archive(
        &ArchiveSettings {
            archive_root: chosen.clone(),
            use_demo: true,
        },
        desktop.path(),
        data.path(),
    );
    assert_eq!(demo.kind, ArchiveKind::Demo);
    assert_eq!(demo.root, demo_root(data.path()));
    assert!(demo.is_demo());

    let setting = active_archive(
        &ArchiveSettings {
            archive_root: chosen,
            use_demo: false,
        },
        desktop.path(),
        data.path(),
    );
    assert_eq!(setting.kind, ArchiveKind::Setting);
    assert_eq!(setting.root, PathBuf::from("/chosen"));

    let default = active_archive(&ArchiveSettings::default(), desktop.path(), data.path());
    assert_eq!(default.kind, ArchiveKind::Default);
    assert_eq!(default.root, desktop.path().join("ChatImport"));
}

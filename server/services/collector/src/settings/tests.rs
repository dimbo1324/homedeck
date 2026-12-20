use std::path::Path;

use super::*;

fn write(dir: &Path, text: &str) -> std::path::PathBuf {
    let path = dir.join("telegram.json");
    std::fs::write(&path, text).unwrap();
    path
}

#[test]
fn a_missing_file_gives_the_server_defaults() {
    let dir = tempfile::tempdir().unwrap();
    let settings = load(&dir.path().join("telegram.json"), None).unwrap();
    assert!(!settings.output.include_sender_names);
    assert!(settings.media.enabled);
    assert_eq!(
        settings.media.types,
        ["voice", "video_note", "photo", "document", "audio"]
    );
    assert_eq!(settings.media.max_file_mb, 20);
    assert_eq!(settings.backfill.max_parallel_chats, 1);
    assert_eq!(settings.recheck.daily_at, "04:00");
    assert_eq!(settings.recheck.timezone, "America/Montevideo");
    assert!(settings.collector.enabled);
    assert_eq!(settings.telegram.api_id, 0);
}

#[test]
fn collection_is_always_on_whatever_the_file_says() {
    let dir = tempfile::tempdir().unwrap();
    let path = write(dir.path(), r#"{"collector":{"enabled":false}}"#);
    assert!(load(&path, None).unwrap().collector.enabled);
}

#[test]
fn the_file_wins_key_by_key_and_keeps_the_other_defaults() {
    let dir = tempfile::tempdir().unwrap();
    let path = write(
        dir.path(),
        r#"{"media":{"max_file_mb":5},"output":{"include_sender_names":true},"telegram":{"api_id":777}}"#,
    );
    let settings = load(&path, None).unwrap();
    assert_eq!(settings.media.max_file_mb, 5);
    assert!(settings.media.enabled);
    assert_eq!(settings.media.types.len(), 5);
    assert!(settings.output.include_sender_names);
    assert_eq!(settings.telegram.api_id, 777);
}

#[test]
fn a_list_in_the_file_replaces_the_default_list() {
    let dir = tempfile::tempdir().unwrap();
    let path = write(dir.path(), r#"{"media":{"types":["voice"]}}"#);
    assert_eq!(load(&path, None).unwrap().media.types, ["voice"]);
}

#[test]
fn the_secret_api_id_overrides_the_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = write(dir.path(), r#"{"telegram":{"api_id":1}}"#);
    assert_eq!(load(&path, Some(424242)).unwrap().telegram.api_id, 424242);
}

#[test]
fn keys_of_other_modules_and_a_byte_order_mark_are_tolerated() {
    let dir = tempfile::tempdir().unwrap();
    let path = write(
        dir.path(),
        "\u{feff}{\"archive_root\":\"/x\",\"use_demo\":true,\"unknown\":{\"a\":1}}",
    );
    assert!(load(&path, None).is_ok());
}

#[test]
fn a_file_that_is_not_json_or_not_an_object_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    for body in ["not json", "[1,2]", "42", "null", ""] {
        let path = write(dir.path(), body);
        assert!(
            matches!(load(&path, None), Err(SettingsError::NotAnObject { .. })),
            "{body:?}"
        );
    }
}

#[test]
fn invalid_values_are_refused_with_a_reason() {
    let dir = tempfile::tempdir().unwrap();
    for body in [
        r#"{"backfill":{"batch_size":0}}"#,
        r#"{"recheck":{"daily_at":"25:99"}}"#,
        r#"{"media":{"types":["hologram"]}}"#,
        r#"{"disk":{"low_watermark_gb":20,"high_watermark_gb":10}}"#,
        r#"{"media":{"max_file_mb":"many"}}"#,
    ] {
        let path = write(dir.path(), body);
        assert!(
            matches!(load(&path, None), Err(SettingsError::Invalid(_))),
            "{body}"
        );
    }
}

#[test]
fn an_unreadable_path_is_a_read_error() {
    let dir = tempfile::tempdir().unwrap();
    assert!(matches!(
        load(dir.path(), None),
        Err(SettingsError::Read { .. })
    ));
}

#[test]
fn merging_is_deep_for_objects_and_replacing_for_everything_else() {
    let mut base = json!({"a": {"b": 1, "c": 2}, "d": [1, 2], "e": 5});
    merge(
        &mut base,
        json!({"a": {"b": 9}, "d": [3], "e": {"x": 1}, "f": true}),
    );
    assert_eq!(
        base,
        json!({"a": {"b": 9, "c": 2}, "d": [3], "e": {"x": 1}, "f": true})
    );
}

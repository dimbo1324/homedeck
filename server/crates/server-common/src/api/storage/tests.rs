use serde_json::json;

use super::*;

#[test]
fn a_prepare_request_without_kinds_means_all() {
    let request: StorageSwitchPrepareRequest =
        serde_json::from_value(json!({ "number": 2 })).unwrap();
    assert_eq!(request.number, 2);
    assert!(request.only.is_empty());
}

#[test]
fn the_kinds_are_the_registrys_words() {
    assert_eq!(STORAGE_KINDS, ["archive", "backups", "exports"]);
}

#[test]
fn an_overview_round_trips_without_a_path_of_a_chat() {
    let part = StoragePartView {
        number: 2,
        host_path: "E:/homedeck-part-2".into(),
        attached: true,
        online: false,
        active_for: vec!["archive".into()],
        opened_at: Some("2026-12-21T06:11:07Z".parse().unwrap()),
        chats: 3,
        messages: 100,
        bytes: 4096,
        first_at: None,
        last_at: None,
        last_seen_at: None,
        offline_since: Some("2026-12-22T01:00:00Z".parse().unwrap()),
    };
    let overview = StorageOverview {
        installation: "inst".into(),
        parts: vec![part],
        busy: false,
    };
    let value = serde_json::to_value(&overview).unwrap();
    let back: StorageOverview = serde_json::from_value(value).unwrap();
    assert_eq!(back, overview);
}

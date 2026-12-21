use serde_json::{Value, json};

use super::*;

#[test]
fn a_reply_is_tagged_by_its_outcome() {
    let done = serde_json::to_value(CollectorReply::Done).unwrap();
    assert_eq!(done, json!({ "outcome": "done" }));
    let chats = serde_json::to_value(CollectorReply::Chats { count: 3 }).unwrap();
    assert_eq!(chats["outcome"], "chats");
    assert_eq!(chats["count"], 3);
    let error = serde_json::to_value(CollectorReply::Error {
        code: "c".into(),
        message: "m".into(),
    })
    .unwrap();
    assert_eq!(error["outcome"], "error");
    let trimmed = serde_json::to_value(CollectorReply::Trimmed {
        parts_deleted: 1,
        records_trimmed: 2,
        freed_bytes: 3,
    })
    .unwrap();
    assert_eq!(trimmed["outcome"], "trimmed");
}

#[test]
fn every_reply_round_trips() {
    let replies = [
        CollectorReply::Done,
        CollectorReply::Chats { count: 1 },
        CollectorReply::Checked { issues: vec![] },
        CollectorReply::Login {
            step: "code_sent".into(),
            problem: None,
            wait_seconds: None,
        },
        CollectorReply::Dialogs { dialogs: vec![] },
        CollectorReply::Wiped {
            chats: 1,
            files: 2,
            bytes: 3,
            offline_parts: vec![2],
        },
        CollectorReply::Switched {
            number: 2,
            chats: 4,
            files: 5,
            bytes: 6,
            skipped_folders: 1,
        },
        CollectorReply::Error {
            code: "x".into(),
            message: "y".into(),
        },
    ];
    for reply in replies {
        let value = serde_json::to_value(&reply).unwrap();
        let back: CollectorReply = serde_json::from_value(value.clone()).unwrap();
        assert_eq!(serde_json::to_value(&back).unwrap(), value);
    }
}

#[test]
fn a_reply_with_an_unknown_outcome_is_refused() {
    assert!(serde_json::from_value::<CollectorReply>(json!({ "outcome": "explode" })).is_err());
}

#[test]
fn a_request_needs_only_its_actor() {
    let request: CollectorRequest = serde_json::from_value(json!({ "actor": "cli" })).unwrap();
    assert!(!request.repair);
    assert_eq!(request.chat_id, None);
    assert_eq!(request.actor, "cli");
}

#[test]
fn the_command_names_are_the_subject_suffixes() {
    assert_eq!(commands::LOGIN_PASSWORD, "login_password");
    assert_eq!(
        crate::subjects::ctl_collector(commands::BACKFILL_DEEPER),
        "ctl.collector.backfill_deeper"
    );
    assert_eq!(
        crate::subjects::ctl_collector(commands::WIPE_ARCHIVE),
        "ctl.collector.wipe_archive"
    );
}

#[test]
fn a_status_serialises_without_a_phone_or_a_message() {
    let status = CollectorStatus {
        at: "2026-12-20T10:00:00Z".parse().unwrap(),
        run_state: "running".into(),
        chats: vec![],
        disk: None,
        flood_waits: vec![],
        warnings: vec![],
        library: vec![],
        library_synced: true,
    };
    let text = serde_json::to_string(&status).unwrap();
    let value: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(value["run_state"], "running");
    assert!(!text.contains("phone"));
}

#[test]
fn a_wipe_reply_from_before_parts_still_reads() {
    let old = json!({ "outcome": "wiped", "chats": 1, "files": 2, "bytes": 3 });
    let reply: CollectorReply = serde_json::from_value(old).unwrap();
    assert!(matches!(
        reply,
        CollectorReply::Wiped { offline_parts, .. } if offline_parts.is_empty()
    ));
}

#[test]
fn a_switch_request_carries_its_part_number() {
    let request: CollectorRequest =
        serde_json::from_value(json!({ "number": 2, "actor": "cli" })).unwrap();
    assert_eq!(request.number, Some(2));
    assert_eq!(commands::STORAGE_SWITCH, "storage_switch");
}

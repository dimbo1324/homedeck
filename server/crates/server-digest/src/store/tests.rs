use jiff::Timestamp;
use knowledge_core::hot::Features;
use server_common::api::DigestItemView;

use super::*;

fn stored() -> StoredItem {
    StoredItem {
        view: DigestItemView {
            no: 2,
            rubric: "Документы".to_string(),
            title: "Заголовок".to_string(),
            body: "Тело".to_string(),
            links: vec!["https://t.me/pub/1".to_string()],
            score: 4.5,
            removed: false,
        },
        item_type: "dup_cluster".to_string(),
        item_id: "9".to_string(),
        features: Features {
            msgs: 3.0,
            ..Features::default()
        },
        chat_ids: vec![1, 2],
        members: vec![StoredMember {
            chat_id: 1,
            msg_id: 10,
        }],
    }
}

#[test]
fn a_stored_item_deserialises_as_the_api_view() {
    let json = serde_json::to_value(stored()).unwrap();
    let view: DigestItemView = serde_json::from_value(json.clone()).unwrap();
    assert_eq!(
        (view.no, view.rubric.as_str(), view.removed),
        (2, "Документы", false)
    );
    assert_eq!(json["features"]["msgs"], 3.0);
    assert_eq!(json["chat_ids"], serde_json::json!([1, 2]));
    assert_eq!(
        json["members"][0],
        serde_json::json!({"chat_id": 1, "msg_id": 10})
    );
    assert_eq!(json["item_type"], "dup_cluster");
    assert_eq!(json["score"], 4.5);
}

#[test]
fn a_stored_item_round_trips() {
    let back: StoredItem = serde_json::from_value(serde_json::to_value(stored()).unwrap()).unwrap();
    assert_eq!(back.view.title, "Заголовок");
    assert_eq!(back.members[0].msg_id, 10);
}

fn row(content: Option<&str>, items: serde_json::Value) -> DigestRow {
    let at = jiff_sqlx::Timestamp::from(Timestamp::from_second(1_800_000_000).unwrap());
    DigestRow {
        period_from: at,
        period_to: at,
        target_chat: "@c".to_string(),
        status: "draft".to_string(),
        content_md: content.map(str::to_string),
        items,
    }
}

#[test]
fn the_title_is_the_first_heading() {
    assert_eq!(
        row(
            Some("# Недельный дайджест\n\n_период_\n"),
            serde_json::json!([])
        )
        .title()
        .as_deref(),
        Some("Недельный дайджест")
    );
}

#[test]
fn no_heading_means_no_title() {
    assert_eq!(row(None, serde_json::json!([])).title(), None);
    assert_eq!(
        row(Some("текст без заголовка"), serde_json::json!([])).title(),
        None
    );
    assert_eq!(row(Some("# \nтекст"), serde_json::json!([])).title(), None);
}

#[test]
fn stored_items_are_read_back_and_garbage_is_corrupt() {
    let good = row(None, serde_json::to_value(vec![stored()]).unwrap());
    assert_eq!(good.stored_items().unwrap().len(), 1);
    let bad = row(None, serde_json::json!({"not": "a list"}));
    assert!(matches!(bad.stored_items(), Err(DigestError::Corrupt(_))));
}

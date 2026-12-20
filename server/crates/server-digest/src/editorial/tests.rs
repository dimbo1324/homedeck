use jiff::Timestamp;
use jiff::tz::TimeZone;
use knowledge_core::hot::Features;
use server_common::api::DigestItemView;

use super::*;
use crate::store::StoredItem;

fn item(no: u32, removed: bool) -> StoredItem {
    StoredItem {
        view: DigestItemView {
            no,
            rubric: "Главное".to_string(),
            title: format!("t{no}"),
            body: String::new(),
            links: Vec::new(),
            score: 1.0,
            removed,
        },
        item_type: "thread".to_string(),
        item_id: "1:1".to_string(),
        features: Features::default(),
        chat_ids: vec![1],
        members: Vec::new(),
    }
}

#[test]
fn the_fallback_title_names_the_period_in_the_owners_zone() {
    let from: Timestamp = "2026-12-01T12:00:00Z".parse().unwrap();
    let to: Timestamp = "2026-12-08T12:00:00Z".parse().unwrap();
    assert_eq!(
        default_title(from, to, &TimeZone::UTC),
        "Дайджест 01.12 – 08.12"
    );
}

#[test]
fn the_zone_can_move_the_date() {
    let from: Timestamp = "2026-12-01T01:00:00Z".parse().unwrap();
    let to: Timestamp = "2026-12-08T01:00:00Z".parse().unwrap();
    let zone = TimeZone::get("America/Montevideo").unwrap();
    assert_eq!(default_title(from, to, &zone), "Дайджест 30.11 – 07.12");
}

#[test]
fn the_fallback_numbers_the_live_items_in_score_order() {
    let mut items = vec![item(5, false), item(6, true), item(7, false)];
    renumber_in_order(&mut items, &[0, 2]);
    assert_eq!(
        [items[0].view.no, items[1].view.no, items[2].view.no],
        [1, 6, 2]
    );
}

use jiff::Timestamp;
use server_common::config::{HotPenalties, HotWeights};

use super::*;

fn window(seconds: i64) -> Window {
    let from = Timestamp::from_second(1_800_000_000).unwrap();
    Window {
        from,
        to: Timestamp::from_second(1_800_000_000 + seconds).unwrap(),
    }
}

#[test]
fn a_window_is_measured_in_whole_days_of_at_least_one() {
    assert_eq!(window(3600).days(), 1);
    assert_eq!(window(86_400).days(), 1);
    assert_eq!(window(7 * 86_400).days(), 7);
    assert_eq!(window(30 * 86_400).days(), 30);
    assert_eq!(window(0).seconds(), 1);
}

#[test]
fn item_types_and_ids_follow_the_stored_contract() {
    let thread = ItemKind::Thread {
        chat_id: -100,
        thread_id: 7,
    };
    assert_eq!(
        (thread.item_type(), thread.item_id().as_str()),
        ("thread", "-100:7")
    );
    let cluster = ItemKind::Cluster { cluster_id: 9 };
    assert_eq!(
        (cluster.item_type(), cluster.item_id().as_str()),
        ("dup_cluster", "9")
    );
    let topic = ItemKind::Topic { topic_id: 3 };
    assert_eq!(
        (topic.item_type(), topic.item_id().as_str()),
        ("topic", "3")
    );
}

#[test]
fn the_configured_weights_and_penalties_are_carried_over() {
    let weights = weights_from(&HotWeights::default());
    assert_eq!(
        (weights.msgs, weights.authors, weights.relevance),
        (1.0, 1.5, 2.0)
    );
    let penalties = penalties_from(&HotPenalties::default());
    assert_eq!(
        (penalties.spam, penalties.service, penalties.stickers_only),
        (3.0, 5.0, 5.0)
    );
    assert_eq!(weight_total(&HotWeights::default()), 9.0);
}

#[test]
fn base_features_carry_the_counts_and_no_flags() {
    let features = base_features(10, 4, 3, 100, 2, 5, 2);
    assert_eq!(
        (features.msgs, features.authors, features.chats),
        (10.0, 4.0, 2.0)
    );
    assert!(!features.spam && !features.service && !features.stickers_only);
    assert_eq!(features.z_trend, 0.0);
}

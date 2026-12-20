use std::collections::HashMap;

use super::*;

fn fused(chat_id: i64, msg_id: i64, date: &str, score: f64) -> Fused {
    Fused {
        key: MsgKey { chat_id, msg_id },
        date: date.parse().unwrap(),
        score,
    }
}

fn groups() -> Groups {
    let mut of = HashMap::new();
    let mut info = HashMap::new();
    for (chat, msg, cluster) in [(1, 1, 10), (2, 5, 10), (3, 9, 10)] {
        of.insert(
            MsgKey {
                chat_id: chat,
                msg_id: msg,
            },
            GroupKey::Cluster(cluster),
        );
    }
    of.insert(
        MsgKey {
            chat_id: 1,
            msg_id: 4,
        },
        GroupKey::Hash(77),
    );
    info.insert(
        GroupKey::Cluster(10),
        GroupInfo {
            copies: 5,
            chat_ids: vec![1, 2, 3],
        },
    );
    info.insert(
        GroupKey::Hash(77),
        GroupInfo {
            copies: 2,
            chat_ids: vec![1],
        },
    );
    Groups { of, info }
}

#[test]
fn copies_collapse_to_the_earliest_one_with_the_best_score() {
    let input = vec![
        fused(2, 5, "2026-12-12T11:00:00Z", 0.9),
        fused(1, 2, "2026-12-11T00:00:00Z", 0.8),
        fused(1, 1, "2026-12-12T10:00:00Z", 0.5),
        fused(3, 9, "2026-12-13T00:00:00Z", 0.1),
    ];
    let out = collapse(input, &groups());
    assert_eq!(out.len(), 2);
    assert_eq!(
        out[0].fused.key,
        MsgKey {
            chat_id: 1,
            msg_id: 1
        }
    );
    assert_eq!(out[0].fused.score, 0.9);
    assert_eq!(out[0].members, 3);
    assert_eq!(
        out[1].fused.key,
        MsgKey {
            chat_id: 1,
            msg_id: 2
        }
    );
}

#[test]
fn the_order_is_that_of_each_groups_best_member() {
    let input = vec![
        fused(1, 2, "2026-12-11T00:00:00Z", 0.9),
        fused(2, 5, "2026-12-12T11:00:00Z", 0.8),
        fused(1, 4, "2026-12-10T00:00:00Z", 0.7),
    ];
    let out = collapse(input, &groups());
    let order: Vec<i64> = out.iter().map(|entry| entry.fused.key.msg_id).collect();
    assert_eq!(order, [2, 5, 4]);
}

#[test]
fn messages_that_are_nobodys_copy_stay_separate() {
    let input = vec![
        fused(8, 1, "2026-12-01T00:00:00Z", 1.0),
        fused(8, 2, "2026-12-01T00:00:00Z", 0.5),
    ];
    assert_eq!(collapse(input, &groups()).len(), 2);
    assert_eq!(
        groups().group_of(MsgKey {
            chat_id: 8,
            msg_id: 1
        }),
        GroupKey::Single(MsgKey {
            chat_id: 8,
            msg_id: 1
        })
    );
}

#[test]
fn the_copy_counts_exclude_the_shown_message_and_its_own_chat() {
    let groups = groups();
    let entries = collapse(vec![fused(1, 1, "2026-12-12T10:00:00Z", 0.9)], &groups);
    assert_eq!(copy_counts(&entries[0], &groups), (4, 2));
}

#[test]
fn copies_seen_in_the_results_count_even_when_the_cluster_is_unknown() {
    let groups = Groups {
        of: HashMap::new(),
        info: HashMap::new(),
    };
    let entry = Collapsed {
        fused: fused(1, 1, "2026-12-12T10:00:00Z", 0.9),
        group: GroupKey::Single(MsgKey {
            chat_id: 1,
            msg_id: 1,
        }),
        members: 3,
    };
    assert_eq!(copy_counts(&entry, &groups), (2, 0));
}

#[test]
fn a_lone_message_has_no_copies() {
    let groups = groups();
    let entries = collapse(vec![fused(8, 1, "2026-12-01T00:00:00Z", 1.0)], &groups);
    assert_eq!(copy_counts(&entries[0], &groups), (0, 0));
}

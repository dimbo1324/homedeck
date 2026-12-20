use super::*;

fn candidate(chat_id: i64, msg_id: i64, date: &str) -> Candidate {
    Candidate {
        key: MsgKey { chat_id, msg_id },
        date: date.parse().unwrap(),
    }
}

fn ids(fused: &[Fused]) -> Vec<i64> {
    fused.iter().map(|f| f.key.msg_id).collect()
}

#[test]
fn a_single_list_keeps_its_order_with_the_rrf_scores() {
    let list = [
        candidate(1, 1, "2026-12-01T00:00:00Z"),
        candidate(1, 2, "2026-12-02T00:00:00Z"),
    ];
    let fused = rrf(&[&list], 60.0);
    assert_eq!(ids(&fused), [1, 2]);
    assert!((fused[0].score - 1.0 / 61.0).abs() < 1e-12);
    assert!((fused[1].score - 1.0 / 62.0).abs() < 1e-12);
}

#[test]
fn a_message_in_two_lists_beats_one_that_tops_only_one() {
    let a = [
        candidate(1, 1, "2026-12-01T00:00:00Z"),
        candidate(1, 2, "2026-12-01T00:00:00Z"),
    ];
    let b = [
        candidate(1, 3, "2026-12-01T00:00:00Z"),
        candidate(1, 2, "2026-12-01T00:00:00Z"),
    ];
    let fused = rrf(&[&a, &b], 60.0);
    assert_eq!(fused[0].key.msg_id, 2);
    assert!((fused[0].score - (1.0 / 62.0 + 1.0 / 62.0)).abs() < 1e-12);
}

#[test]
fn equal_scores_are_ordered_by_newest_date_then_key() {
    let a = [candidate(1, 1, "2026-12-01T00:00:00Z")];
    let b = [candidate(1, 2, "2026-12-05T00:00:00Z")];
    assert_eq!(ids(&rrf(&[&a, &b], 60.0)), [2, 1]);
    let c = [candidate(1, 7, "2026-12-01T00:00:00Z")];
    let d = [candidate(1, 3, "2026-12-01T00:00:00Z")];
    assert_eq!(ids(&rrf(&[&c, &d], 60.0)), [3, 7]);
}

#[test]
fn the_same_message_id_in_two_chats_is_two_messages() {
    let list = [
        candidate(1, 1, "2026-12-01T00:00:00Z"),
        candidate(2, 1, "2026-12-01T00:00:00Z"),
    ];
    assert_eq!(rrf(&[&list], 60.0).len(), 2);
}

#[test]
fn nothing_in_nothing_out() {
    assert!(rrf(&[], 60.0).is_empty());
    let empty: [Candidate; 0] = [];
    assert!(rrf(&[&empty], 60.0).is_empty());
}

#[test]
fn a_smaller_k_weights_the_top_rank_more() {
    let list = [
        candidate(1, 1, "2026-12-01T00:00:00Z"),
        candidate(1, 2, "2026-12-01T00:00:00Z"),
    ];
    let sharp = rrf(&[&list], 1.0);
    let flat = rrf(&[&list], 100.0);
    assert!(sharp[0].score / sharp[1].score > flat[0].score / flat[1].score);
}

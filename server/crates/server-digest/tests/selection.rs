use knowledge_core::hot::{MmrCandidate, mmr};

fn candidate(score: f64, chats: &[i64]) -> (f64, Vec<i64>) {
    (score, chats.to_vec())
}

fn run(items: &[(f64, Vec<i64>)], lambda: f64, top_n: usize, max_per_chat: usize) -> Vec<usize> {
    let input: Vec<MmrCandidate<'_>> = items
        .iter()
        .map(|(score, chats)| MmrCandidate {
            score: *score,
            embedding: None,
            chat_ids: chats,
        })
        .collect();
    mmr(&input, lambda, top_n, max_per_chat)
}

#[test]
fn no_more_than_the_quota_comes_from_one_chat() {
    let items: Vec<_> = (0..6).map(|n| candidate(10.0 - n as f64, &[1])).collect();
    assert_eq!(run(&items, 0.7, 7, 3), vec![0, 1, 2]);
}

#[test]
fn the_top_n_limit_and_score_order_hold_without_embeddings() {
    let items = vec![
        candidate(1.0, &[1]),
        candidate(9.0, &[2]),
        candidate(5.0, &[3]),
    ];
    assert_eq!(run(&items, 0.7, 2, 3), vec![1, 2]);
}

#[test]
fn an_item_spanning_a_full_chat_is_skipped_for_the_next_one() {
    let items = vec![
        candidate(9.0, &[1]),
        candidate(8.0, &[1]),
        candidate(7.0, &[1, 2]),
        candidate(1.0, &[2]),
    ];
    assert_eq!(run(&items, 0.7, 4, 2), vec![0, 1, 3]);
}

#[test]
fn similar_items_are_spread_out_by_the_diversity_term() {
    let near = [1.0f32, 0.0];
    let also_near = [0.99f32, 0.01];
    let far = [0.0f32, 1.0];
    let chats = [vec![1], vec![2], vec![3]];
    let input = [
        MmrCandidate {
            score: 10.0,
            embedding: Some(&near),
            chat_ids: &chats[0],
        },
        MmrCandidate {
            score: 9.5,
            embedding: Some(&also_near),
            chat_ids: &chats[1],
        },
        MmrCandidate {
            score: 8.0,
            embedding: Some(&far),
            chat_ids: &chats[2],
        },
    ];
    assert_eq!(mmr(&input, 0.5, 2, 3), vec![0, 2]);
}

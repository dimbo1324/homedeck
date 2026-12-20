use proptest::prelude::*;

use super::*;

fn weights() -> Weights {
    Weights {
        msgs: 1.0,
        authors: 1.5,
        replies: 1.0,
        views: 0.5,
        forwards: 0.5,
        reactions: 0.5,
        spread: 1.0,
        trend: 1.0,
        relevance: 2.0,
    }
}

fn penalties() -> Penalties {
    Penalties {
        spam: 3.0,
        service: 5.0,
        stickers_only: 5.0,
    }
}

fn base() -> Features {
    Features {
        msgs: 20.0,
        authors: 5.0,
        replies: 8.0,
        chats: 2.0,
        relevance: 0.5,
        ..Features::default()
    }
}

#[test]
fn nothing_scores_zero() {
    assert_eq!(score(&Features::default(), &weights(), &penalties()), 0.0);
}

#[test]
fn more_of_anything_scores_higher() {
    let w = weights();
    let p = penalties();
    let low = score(&base(), &w, &p);
    for bump in [
        Features {
            msgs: 200.0,
            ..base()
        },
        Features {
            authors: 50.0,
            ..base()
        },
        Features {
            replies: 80.0,
            ..base()
        },
        Features {
            views: 100_000.0,
            ..base()
        },
        Features {
            forwards: 40.0,
            ..base()
        },
        Features {
            reactions: 40.0,
            ..base()
        },
        Features {
            chats: 6.0,
            ..base()
        },
        Features {
            z_trend: 3.0,
            ..base()
        },
        Features {
            relevance: 0.9,
            ..base()
        },
    ] {
        assert!(score(&bump, &w, &p) > low);
    }
}

#[test]
fn a_negative_trend_is_not_a_penalty() {
    let w = weights();
    let p = penalties();
    assert_eq!(
        score(
            &Features {
                z_trend: -4.0,
                ..base()
            },
            &w,
            &p
        ),
        score(&base(), &w, &p)
    );
}

#[test]
fn penalties_subtract_exactly() {
    let w = weights();
    let p = penalties();
    let clean = score(&base(), &w, &p);
    assert!(
        (clean
            - score(
                &Features {
                    spam: true,
                    ..base()
                },
                &w,
                &p
            )
            - 3.0)
            .abs()
            < 1e-9
    );
    assert!(
        (clean
            - score(
                &Features {
                    service: true,
                    ..base()
                },
                &w,
                &p
            )
            - 5.0)
            .abs()
            < 1e-9
    );
    assert!(
        (clean
            - score(
                &Features {
                    stickers_only: true,
                    ..base()
                },
                &w,
                &p
            )
            - 5.0)
            .abs()
            < 1e-9
    );
}

#[test]
fn one_chat_is_no_spread() {
    assert_eq!(spread(0.0), 0.0);
    assert_eq!(spread(1.0), 0.0);
    assert!(spread(3.0) > 0.0);
}

#[test]
fn the_feature_vector_follows_the_weights_order() {
    let vector = feature_vector(&Features {
        msgs: 1.0,
        relevance: 2.0,
        z_trend: -1.0,
        ..Features::default()
    });
    assert!((vector[0] - 2f64.ln()).abs() < 1e-9);
    assert_eq!(vector[7], 0.0);
    assert_eq!(vector[8], 1.0);
}

#[test]
fn no_history_means_no_trend() {
    assert_eq!(z_score(100.0, &[]), 0.0);
}

#[test]
fn a_trend_is_the_deviation_from_the_own_norm() {
    assert!((z_score(20.0, &[10.0, 10.0, 10.0, 10.0]) - 10.0).abs() < 1e-9);
    assert!(z_score(10.0, &[10.0, 10.0]).abs() < 1e-9);
    assert!(z_score(0.0, &[10.0, 10.0]) < 0.0);
}

#[test]
fn a_noisy_history_dampens_the_trend() {
    let steady = z_score(20.0, &[10.0, 10.0, 10.0, 10.0]);
    let noisy = z_score(20.0, &[0.0, 20.0, 0.0, 20.0]);
    assert!(noisy < steady);
}

fn candidate<'a>(
    score: f64,
    embedding: Option<&'a [f32]>,
    chat_ids: &'a [i64],
) -> MmrCandidate<'a> {
    MmrCandidate {
        score,
        embedding,
        chat_ids,
    }
}

#[test]
fn without_embeddings_the_order_is_by_score() {
    let chats = [[1i64], [2], [3]];
    let candidates = [
        candidate(1.0, None, &chats[0]),
        candidate(9.0, None, &chats[1]),
        candidate(5.0, None, &chats[2]),
    ];
    assert_eq!(mmr(&candidates, 0.7, 3, 3), [1, 2, 0]);
}

#[test]
fn a_near_copy_loses_to_something_different() {
    let (a, b, c) = ([1.0f32, 0.0], [1.0f32, 0.0], [0.0f32, 1.0]);
    let chats = [[1i64], [2], [3]];
    let candidates = [
        candidate(10.0, Some(&a), &chats[0]),
        candidate(9.0, Some(&b), &chats[1]),
        candidate(1.0, Some(&c), &chats[2]),
    ];
    assert_eq!(mmr(&candidates, 0.5, 2, 3), [0, 2]);
}

#[test]
fn one_chat_never_gets_more_than_its_quota() {
    let chat = [7i64];
    let other = [8i64];
    let candidates = [
        candidate(9.0, None, &chat),
        candidate(8.0, None, &chat),
        candidate(7.0, None, &chat),
        candidate(1.0, None, &other),
    ];
    assert_eq!(mmr(&candidates, 0.7, 4, 2), [0, 1, 3]);
}

#[test]
fn top_n_bounds_the_pick_and_nothing_is_picked_from_nothing() {
    let chats = [[1i64], [2]];
    let candidates = [
        candidate(2.0, None, &chats[0]),
        candidate(1.0, None, &chats[1]),
    ];
    assert_eq!(mmr(&candidates, 0.7, 1, 3), [0]);
    assert!(mmr(&[], 0.7, 5, 3).is_empty());
    assert!(mmr(&candidates, 0.7, 0, 3).is_empty());
}

proptest! {
    #[test]
    fn the_score_never_decreases_with_more_messages(msgs in 0.0f64..1e6, extra in 0.0f64..1e6) {
        let (w, p) = (weights(), penalties());
        let low = score(&Features { msgs, ..Features::default() }, &w, &p);
        let high = score(&Features { msgs: msgs + extra, ..Features::default() }, &w, &p);
        prop_assert!(high >= low);
    }

    #[test]
    fn mmr_picks_distinct_indices_within_bounds(scores in proptest::collection::vec(0.0f64..100.0, 0..12), top_n in 0usize..15) {
        let chats: Vec<[i64; 1]> = (0..scores.len()).map(|i| [(i % 3) as i64]).collect();
        let candidates: Vec<MmrCandidate<'_>> = scores
            .iter()
            .zip(chats.iter())
            .map(|(score, chat)| MmrCandidate { score: *score, embedding: None, chat_ids: chat })
            .collect();
        let picked = mmr(&candidates, 0.7, top_n, 2);
        prop_assert!(picked.len() <= top_n.min(scores.len()));
        let mut unique = picked.clone();
        unique.sort_unstable();
        unique.dedup();
        prop_assert_eq!(unique.len(), picked.len());
        for chat in 0..3 {
            prop_assert!(picked.iter().filter(|i| chats[**i][0] == chat).count() <= 2);
        }
    }
}

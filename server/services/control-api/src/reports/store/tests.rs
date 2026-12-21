use pretty_assertions::assert_eq;
use proptest::prelude::*;

use super::*;

fn row(buckets: Vec<i64>) -> FigureRow {
    FigureRow {
        day: "2026-12-20".into(),
        service: "agent".into(),
        process: "tools.call".into(),
        label: "tool=search_messages".into(),
        outcome: "ok".into(),
        count: 7,
        total_ms: 700,
        max_ms: 250,
        buckets,
        tokens_in: 1,
        tokens_out: 2,
        events: 3,
        bytes: 4,
        chars: 5,
        row_count: 6,
    }
}

#[test]
fn a_stored_row_turns_back_into_its_key_and_sums() {
    let mut buckets = vec![0_i64; BUCKETS];
    buckets[3] = 5;
    buckets[8] = 2;
    let (key, sums) = row(buckets.clone()).into_parts();
    assert_eq!(
        key,
        Key {
            day: "2026-12-20".into(),
            service: "agent".into(),
            process: "tools.call".into(),
            label: "tool=search_messages".into(),
            outcome: "ok".into(),
        }
    );
    assert_eq!(sums.count, 7);
    assert_eq!(sums.total_ms, 700);
    assert_eq!(sums.max_ms, 250);
    assert_eq!(sums.tokens_in, 1);
    assert_eq!(sums.tokens_out, 2);
    assert_eq!(sums.events, 3);
    assert_eq!(sums.bytes, 4);
    assert_eq!(sums.chars, 5);
    assert_eq!(sums.row_count, 6);
    assert_eq!(sums.buckets.to_vec(), buckets);
}

#[test]
fn buckets_stored_by_an_older_shape_are_padded_and_extra_ones_dropped() {
    let (_, short) = row(vec![1, 2, 3]).into_parts();
    assert_eq!(&short.buckets[..4], &[1, 2, 3, 0]);
    assert_eq!(short.buckets.len(), BUCKETS);
    let (_, long) = row(vec![1; BUCKETS + 5]).into_parts();
    assert_eq!(long.buckets, [1; BUCKETS]);
    let (_, none) = row(Vec::new()).into_parts();
    assert_eq!(none.buckets, [0; BUCKETS]);
}

#[test]
fn the_upsert_binds_fifteen_values_and_adds_to_what_a_day_already_holds() {
    for number in 1..=15 {
        assert!(UPSERT_FIGURE.contains(&format!("${number}")), "${number}");
    }
    assert!(!UPSERT_FIGURE.contains("$16"));
    assert!(UPSERT_FIGURE.contains("ON CONFLICT (day, service, process, label, outcome)"));
    for added in [
        "count = f.count + EXCLUDED.count",
        "total_ms = f.total_ms + EXCLUDED.total_ms",
        "max_ms = GREATEST(f.max_ms, EXCLUDED.max_ms)",
        "tokens_in = f.tokens_in + EXCLUDED.tokens_in",
        "tokens_out = f.tokens_out + EXCLUDED.tokens_out",
        "events = f.events + EXCLUDED.events",
        "bytes = f.bytes + EXCLUDED.bytes",
        "chars = f.chars + EXCLUDED.chars",
        "row_count = f.row_count + EXCLUDED.row_count",
    ] {
        assert!(UPSERT_FIGURE.contains(added), "{added}");
    }
    assert!(UPSERT_FIGURE.contains("WITH ORDINALITY"));
    assert!(UPSERT_FIGURE.contains("ORDER BY t.n"));
}

#[test]
fn the_newest_sixty_reports_of_each_kind_are_kept() {
    assert_eq!(KEEP_REPORTS, 60);
}

proptest! {
    #[test]
    fn the_buckets_of_a_row_always_come_back_sixteen_wide_and_unchanged_where_they_fit(
        buckets in proptest::collection::vec(0i64..1_000_000, 0..40),
    ) {
        let (_, sums) = row(buckets.clone()).into_parts();
        prop_assert_eq!(sums.buckets.len(), BUCKETS);
        for (index, value) in sums.buckets.iter().enumerate() {
            prop_assert_eq!(*value, buckets.get(index).copied().unwrap_or(0));
        }
    }
}

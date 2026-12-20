use std::collections::HashMap;

use proptest::prelude::*;

use super::{CountMin, HyperLogLog, SketchError, TopK};

fn keys(stream: &[u16]) -> HashMap<u16, u32> {
    let mut truth = HashMap::new();
    for key in stream {
        *truth.entry(*key).or_insert(0) += 1;
    }
    truth
}

mod count_min {
    use super::*;

    proptest! {
        #[test]
        fn an_estimate_is_never_below_the_true_count(stream in proptest::collection::vec(0u16..400, 0..1500)) {
            let mut sketch = CountMin::new();
            for key in &stream {
                sketch.add(&key.to_le_bytes(), 1);
            }
            for (key, count) in keys(&stream) {
                prop_assert!(sketch.estimate(&key.to_le_bytes()) >= count);
            }
        }

        #[test]
        fn most_estimates_stay_within_epsilon_n(stream in proptest::collection::vec(0u16..400, 1..1500)) {
            let mut sketch = CountMin::new();
            for key in &stream {
                sketch.add(&key.to_le_bytes(), 1);
            }
            let allowed = (super::super::cms::EPSILON * stream.len() as f64).ceil() as u32;
            let truth = keys(&stream);
            let over = truth
                .iter()
                .filter(|(key, count)| sketch.estimate(&key.to_le_bytes()) > **count + allowed)
                .count();
            prop_assert!(over * 20 <= truth.len(), "{over} of {} keys over the bound", truth.len());
        }

        #[test]
        fn merging_equals_counting_the_union(
            left in proptest::collection::vec(0u16..300, 0..600),
            right in proptest::collection::vec(0u16..300, 0..600),
        ) {
            let (mut a, mut b, mut both) = (CountMin::new(), CountMin::new(), CountMin::new());
            for key in &left {
                a.add(&key.to_le_bytes(), 1);
                both.add(&key.to_le_bytes(), 1);
            }
            for key in &right {
                b.add(&key.to_le_bytes(), 1);
                both.add(&key.to_le_bytes(), 1);
            }
            a.merge(&b).unwrap();
            prop_assert_eq!(a, both);
        }

        #[test]
        fn the_codec_round_trips(stream in proptest::collection::vec(0u16..5000, 0..400)) {
            let mut sketch = CountMin::new();
            for key in &stream {
                sketch.add(&key.to_le_bytes(), 1);
            }
            prop_assert_eq!(CountMin::decode(&sketch.encode()).unwrap(), sketch);
        }
    }

    #[test]
    fn the_default_shape_follows_epsilon_and_delta() {
        assert_eq!(super::super::cms::default_width(), 2719);
        assert_eq!(super::super::cms::default_depth(), 5);
    }

    #[test]
    fn a_sparse_sketch_is_encoded_smaller_than_a_dense_one() {
        let mut sparse = CountMin::new();
        sparse.add(b"one", 1);
        let mut dense = CountMin::new();
        for key in 0u32..6000 {
            dense.add(&key.to_le_bytes(), 1);
        }
        let sparse_bytes = sparse.encode();
        let dense_bytes = dense.encode();
        assert!(sparse_bytes.len() < 100);
        assert!(dense_bytes.len() > 40_000);
        assert_eq!(CountMin::decode(&sparse_bytes).unwrap(), sparse);
        assert_eq!(CountMin::decode(&dense_bytes).unwrap(), dense);
    }

    #[test]
    fn a_wrong_magic_a_wrong_version_and_a_cut_are_refused() {
        let mut bytes = CountMin::new().encode();
        assert!(matches!(
            CountMin::decode(&bytes[..6]),
            Err(SketchError::Truncated)
        ));
        bytes[4] = 9;
        assert!(matches!(
            CountMin::decode(&bytes),
            Err(SketchError::Version(9))
        ));
        bytes[4] = 1;
        bytes[0] = b'X';
        assert!(matches!(
            CountMin::decode(&bytes),
            Err(SketchError::BadMagic(_))
        ));
    }

    #[test]
    fn sketches_of_different_shapes_do_not_merge() {
        let mut a = CountMin::with_shape(10, 2);
        let b = CountMin::with_shape(11, 2);
        assert!(matches!(a.merge(&b), Err(SketchError::Shape(_))));
    }

    #[test]
    fn a_huge_declared_shape_is_malformed() {
        let mut bytes = CountMin::with_shape(2, 2).encode();
        bytes[5..9].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(matches!(
            CountMin::decode(&bytes),
            Err(SketchError::Malformed(_))
        ));
    }

    #[test]
    fn totals_and_emptiness_follow_the_counts() {
        let mut sketch = CountMin::new();
        assert!(sketch.is_empty());
        sketch.add(b"a", 3);
        assert_eq!(sketch.total(), 3);
        assert!(!sketch.is_empty());
    }
}

mod top_k {
    use super::*;

    proptest! {
        #[test]
        fn counts_bound_the_truth_and_heavy_hitters_are_kept(
            stream in proptest::collection::vec(0u16..60, 1..2000)
        ) {
            let capacity = 10;
            let mut summary = TopK::with_capacity(capacity);
            for key in &stream {
                summary.add(&key.to_string(), 1);
            }
            let truth = keys(&stream);
            let n = stream.len() as u64;
            let tracked: HashMap<String, (u64, u64)> =
                summary.top().into_iter().map(|e| (e.term, (e.count, e.error))).collect();
            for (term, (count, error)) in &tracked {
                let real = u64::from(*truth.get(&term.parse::<u16>().unwrap()).unwrap_or(&0));
                prop_assert!(*count >= real, "never under-counts");
                prop_assert!(count - error <= real, "count minus error is a lower bound");
            }
            for (key, real) in &truth {
                if u64::from(*real) > n / capacity as u64 {
                    prop_assert!(tracked.contains_key(&key.to_string()), "a heavy hitter was lost");
                }
            }
        }

        #[test]
        fn a_merge_keeps_the_guarantees(
            left in proptest::collection::vec(0u16..40, 1..800),
            right in proptest::collection::vec(0u16..40, 1..800),
        ) {
            let capacity = 8;
            let (mut a, mut b) = (TopK::with_capacity(capacity), TopK::with_capacity(capacity));
            for key in &left { a.add(&key.to_string(), 1); }
            for key in &right { b.add(&key.to_string(), 1); }
            a.merge(&b);
            let mut all = left.clone();
            all.extend(&right);
            let truth = keys(&all);
            prop_assert!(a.len() <= capacity);
            for entry in a.top() {
                let real = u64::from(*truth.get(&entry.term.parse::<u16>().unwrap()).unwrap_or(&0));
                prop_assert!(entry.count >= real);
                prop_assert!(entry.count - entry.error <= real);
            }
        }

        #[test]
        fn the_codec_round_trips(stream in proptest::collection::vec(0u16..500, 0..600)) {
            let mut summary = TopK::with_capacity(50);
            for key in &stream { summary.add(&format!("term {key}"), 1); }
            let decoded = TopK::decode(&summary.encode()).unwrap();
            prop_assert_eq!(decoded.top(), summary.top());
        }
    }

    #[test]
    fn a_full_summary_replaces_its_smallest_term_and_inherits_its_count() {
        let mut summary = TopK::with_capacity(2);
        summary.add("a", 5);
        summary.add("b", 2);
        summary.add("c", 1);
        let top = summary.top();
        assert_eq!(top.len(), 2);
        assert_eq!((top[0].term.as_str(), top[0].count), ("a", 5));
        assert_eq!(
            (top[1].term.as_str(), top[1].count, top[1].error),
            ("c", 3, 2)
        );
    }

    #[test]
    fn empty_oversized_and_zero_adds_are_ignored() {
        let mut summary = TopK::with_capacity(3);
        summary.add("", 1);
        summary.add("x", 0);
        summary.add(&"y".repeat(300), 1);
        assert!(summary.is_empty());
    }

    #[test]
    fn a_wrong_magic_and_a_count_beyond_capacity_are_refused() {
        let mut summary = TopK::with_capacity(4);
        summary.add("a", 1);
        let mut bytes = summary.encode();
        bytes[1] = b'Z';
        assert!(matches!(
            TopK::decode(&bytes),
            Err(SketchError::BadMagic(_))
        ));
        assert!(matches!(TopK::decode(&[]), Err(SketchError::Truncated)));
        let mut bad = TopK::with_capacity(4).encode();
        bad[5] = 0;
        bad[6] = 5;
        assert!(matches!(TopK::decode(&bad), Err(SketchError::Malformed(_))));
    }
}

mod hyper_log_log {
    use super::*;

    fn filled(distinct: i64) -> HyperLogLog {
        let mut hll = HyperLogLog::new();
        for id in 0..distinct {
            hll.add_i64(id * 7919 + 13);
        }
        hll
    }

    #[test]
    fn the_estimate_is_within_three_sigma_for_1k_and_100k_distinct() {
        for distinct in [1_000i64, 100_000] {
            let estimate = filled(distinct).estimate() as f64;
            let error = (estimate - distinct as f64).abs() / distinct as f64;
            assert!(error < 0.05, "{distinct} distinct estimated as {estimate}");
        }
    }

    #[test]
    fn repeats_do_not_change_the_estimate_and_empty_is_zero() {
        let mut hll = filled(500);
        let before = hll.estimate();
        for id in 0..500i64 {
            hll.add_i64(id * 7919 + 13);
        }
        assert_eq!(hll.estimate(), before);
        assert_eq!(HyperLogLog::new().estimate(), 0);
        assert!(HyperLogLog::new().is_empty());
    }

    proptest! {
        #[test]
        fn a_merge_equals_the_union(
            left in proptest::collection::vec(any::<i64>(), 0..300),
            right in proptest::collection::vec(any::<i64>(), 0..300),
        ) {
            let (mut a, mut b, mut both) = (HyperLogLog::new(), HyperLogLog::new(), HyperLogLog::new());
            for id in &left { a.add_i64(*id); both.add_i64(*id); }
            for id in &right { b.add_i64(*id); both.add_i64(*id); }
            a.merge(&b);
            prop_assert_eq!(a, both);
        }

        #[test]
        fn the_codec_round_trips(ids in proptest::collection::vec(any::<i64>(), 0..3000)) {
            let mut hll = HyperLogLog::new();
            for id in &ids { hll.add_i64(*id); }
            prop_assert_eq!(HyperLogLog::decode(&hll.encode()).unwrap(), hll);
        }
    }

    #[test]
    fn a_sparse_encoding_is_small_and_a_dense_one_is_the_register_array() {
        assert!(filled(5).encode().len() < 64);
        assert!(filled(100_000).encode().len() > 4_000);
    }

    #[test]
    fn a_wrong_magic_version_precision_and_a_cut_are_refused() {
        let mut bytes = filled(10).encode();
        assert!(matches!(
            HyperLogLog::decode(&bytes[..3]),
            Err(SketchError::Truncated)
        ));
        bytes[5] = 11;
        assert!(matches!(
            HyperLogLog::decode(&bytes),
            Err(SketchError::Shape(_))
        ));
        bytes[5] = 12;
        bytes[4] = 2;
        assert!(matches!(
            HyperLogLog::decode(&bytes),
            Err(SketchError::Version(2))
        ));
        bytes[4] = 1;
        bytes[2] = b'?';
        assert!(matches!(
            HyperLogLog::decode(&bytes),
            Err(SketchError::BadMagic(_))
        ));
    }
}

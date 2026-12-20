use crate::sketch::{CountMin, HyperLogLog, SketchError, TopK};

use super::{clamp_i32, merged};

fn cms_with(key: &[u8], count: u32) -> CountMin {
    let mut sketch = CountMin::new();
    sketch.add(key, count);
    sketch
}

#[test]
fn nothing_stored_means_the_delta_is_written_as_it_is() {
    let delta = cms_with(b"a", 2);
    let result = merged(None, &delta, 1, CountMin::decode, |s, d| s.merge(d));
    assert_eq!(result, delta);
}

#[test]
fn a_stored_sketch_is_merged_with_the_delta() {
    let stored = cms_with(b"a", 3);
    let delta = cms_with(b"a", 2);
    let result = merged(Some(stored.encode()), &delta, 1, CountMin::decode, |s, d| s.merge(d));
    assert_eq!(result.estimate(b"a"), 5);
    assert_eq!(result.total(), 5);
}

#[test]
fn an_unreadable_stored_sketch_is_replaced_by_the_delta() {
    let delta = cms_with(b"a", 2);
    let result = merged(Some(vec![1, 2, 3]), &delta, 1, CountMin::decode, |s, d| s.merge(d));
    assert_eq!(result, delta);
}

#[test]
fn a_stored_sketch_of_another_shape_is_replaced_by_the_delta() {
    let delta = cms_with(b"a", 2);
    let other = CountMin::with_shape(10, 2);
    let result = merged(Some(other.encode()), &delta, 1, CountMin::decode, |s, d| s.merge(d));
    assert_eq!(result, delta);
}

#[test]
fn top_k_and_authors_merge_through_the_same_helper() {
    let mut stored = TopK::new();
    stored.add("bank", 4);
    let mut delta = TopK::new();
    delta.add("bank", 1);
    let result = merged(Some(stored.encode()), &delta, 1, TopK::decode, |s, d| {
        s.merge(d);
        Ok::<(), SketchError>(())
    });
    assert_eq!(result.top()[0].count, 5);

    let mut hll = HyperLogLog::new();
    hll.add_i64(1);
    let mut other = HyperLogLog::new();
    other.add_i64(2);
    let result = merged(Some(hll.encode()), &other, 1, HyperLogLog::decode, |s, d| {
        s.merge(d);
        Ok(())
    });
    assert_eq!(result.estimate(), 2);
}

#[test]
fn counts_beyond_i32_are_clamped() {
    assert_eq!(clamp_i32(5), 5);
    assert_eq!(clamp_i32(u64::MAX), i32::MAX);
}

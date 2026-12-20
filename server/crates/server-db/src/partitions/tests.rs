use super::*;

#[test]
fn a_month_is_keyed_by_year_and_month_in_utc() {
    let at: Timestamp = "2026-12-31T23:59:59Z".parse().unwrap();
    assert_eq!(month_key(at), "2026-12");
    let next: Timestamp = "2027-01-01T00:00:00Z".parse().unwrap();
    assert_eq!(month_key(next), "2027-01");
}

#[test]
fn a_fresh_cache_knows_no_month() {
    let cache = PartitionCache::default();
    assert!(cache.known.lock().unwrap().is_empty());
}

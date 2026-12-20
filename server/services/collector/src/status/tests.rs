use std::sync::Arc;

use super::*;

#[test]
fn a_new_cache_says_starting() {
    let cache = StatusCache::new();
    assert_eq!(cache.run_state(), "starting");
    assert!(cache.snapshot().chats.is_empty());
}

#[test]
fn what_is_set_is_what_is_read_and_the_snapshot_is_stamped_now() {
    let cache = StatusCache::new();
    let mut status = blank(
        run_state::NOT_CONFIGURED,
        vec!["no credentials".to_string()],
    );
    status.at = Timestamp::UNIX_EPOCH;
    cache.set(status);
    assert_eq!(cache.run_state(), "not_configured");
    let snapshot = cache.snapshot();
    assert_eq!(snapshot.warnings, ["no credentials"]);
    assert!(snapshot.at > Timestamp::UNIX_EPOCH);
}

#[test]
fn the_fingerprint_ignores_the_moment_and_sees_everything_else() {
    let mut a = blank("running", Vec::new());
    let mut b = a.clone();
    a.at = Timestamp::UNIX_EPOCH;
    b.at = Timestamp::now();
    assert_eq!(fingerprint(&a), fingerprint(&b));
    b.warnings.push("x".to_string());
    assert_ne!(fingerprint(&a), fingerprint(&b));
    let mut c = a.clone();
    c.library_synced = true;
    assert_ne!(fingerprint(&a), fingerprint(&c));
}

#[tokio::test]
async fn the_collector_is_ready_in_every_state_but_error() {
    let cache = Arc::new(StatusCache::new());
    let check = CollectorReady(Arc::clone(&cache));
    assert_eq!(check.name(), "collector");
    for state in [
        "starting",
        "need_login",
        "not_configured",
        "running",
        "paused",
        "stopped",
    ] {
        cache.set(blank(state, Vec::new()));
        assert!(check.check().await.is_ok(), "{state}");
    }
    cache.set(blank(run_state::ERROR, Vec::new()));
    assert_eq!(check.check().await, Err("error".to_string()));
}

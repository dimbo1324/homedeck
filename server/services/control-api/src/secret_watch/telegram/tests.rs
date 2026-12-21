use jiff::Timestamp;
use serde_json::json;
use server_common::ctl::CollectorStatus;

use super::*;

fn cached(run_state: &str, seen_at: Timestamp) -> CachedStatus {
    let status: CollectorStatus = serde_json::from_value(json!({
        "at": seen_at.to_string(), "run_state": run_state, "chats": [], "disk": null,
        "flood_waits": [], "warnings": [], "library": [], "library_synced": true
    }))
    .expect("a status");
    CachedStatus { status, seen_at }
}

fn at(text: &str) -> Timestamp {
    text.parse().expect("a time")
}

#[test]
fn a_running_collector_means_a_working_session_and_a_login_request_means_a_refused_one() {
    let now = at("2026-12-21T10:00:00Z");
    let seen = at("2026-12-21T09:30:00Z");
    assert_eq!(verdict(Some(&cached("running", seen)), now), Verdict::Valid);
    assert_eq!(verdict(Some(&cached("paused", seen)), now), Verdict::Valid);
    assert_eq!(
        verdict(Some(&cached("need_login", seen)), now),
        Verdict::Rejected
    );
    assert_eq!(
        verdict(Some(&cached("not_configured", seen)), now),
        Verdict::NotSet
    );
    assert_eq!(verdict(Some(&cached("error", seen)), now), Verdict::Unknown);
}

#[test]
fn no_status_or_a_stale_one_says_nothing() {
    let now = at("2026-12-21T10:00:00Z");
    assert_eq!(verdict(None, now), Verdict::Unknown);
    let old = cached("need_login", at("2026-12-21T01:00:00Z"));
    assert_eq!(verdict(Some(&old), now), Verdict::Unknown);
}

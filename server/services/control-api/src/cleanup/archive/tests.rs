use pretty_assertions::assert_eq;

use super::*;

#[test]
fn a_busy_collector_is_told_apart_from_a_refusing_one() {
    assert_eq!(refusal("busy").reason, Reason::CollectorBusy);
    assert_eq!(refusal("not_running").reason, Reason::CollectorUnavailable);
    assert_eq!(
        refusal("not_configured").reason,
        Reason::CollectorUnavailable
    );
    assert_eq!(refusal("wipe_incomplete").reason, Reason::CollectorRefused);
    assert_eq!(refusal("anything else").reason, Reason::CollectorRefused);
}

#[test]
fn the_wipe_is_given_longer_than_an_ordinary_command() {
    assert!(WIPE_TIMEOUT > Duration::from_secs(60));
}

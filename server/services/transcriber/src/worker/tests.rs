use jiff::Timestamp;

use super::*;

fn at(rfc3339: &str) -> Timestamp {
    rfc3339.parse().unwrap()
}

fn config(window: &str) -> ServerConfig {
    let mut config = ServerConfig::default();
    config.gpu.night_window = window.to_string();
    config
}

// The default zone is America/Montevideo, UTC-3 all year.
#[test]
fn the_night_window_is_read_in_the_owners_zone() {
    let config = config("01:00-07:00");
    assert!(in_window_at(at("2026-12-20T04:00:00Z"), &config), "01:00 local");
    assert!(in_window_at(at("2026-12-20T09:59:59Z"), &config), "06:59 local");
    assert!(!in_window_at(at("2026-12-20T10:00:00Z"), &config), "07:00 local ends it");
    assert!(!in_window_at(at("2026-12-20T03:59:59Z"), &config), "00:59 local");
    assert!(!in_window_at(at("2026-12-20T18:00:00Z"), &config), "15:00 local");
}

#[test]
fn a_window_that_wraps_midnight_covers_both_sides() {
    let config = config("22:00-06:00");
    assert!(in_window_at(at("2026-12-21T01:00:00Z"), &config), "22:00 local");
    assert!(in_window_at(at("2026-12-20T05:00:00Z"), &config), "02:00 local");
    assert!(!in_window_at(at("2026-12-20T09:00:00Z"), &config), "06:00 local");
    assert!(!in_window_at(at("2026-12-20T15:00:00Z"), &config), "12:00 local");
}

#[test]
fn a_malformed_window_is_never_the_night() {
    assert!(!in_window_at(at("2026-12-20T05:00:00Z"), &config("night")));
}

#[test]
fn a_long_recording_by_day_waits_and_by_night_runs() {
    assert!(should_defer(Some(21.0 * 60.0), 20, false));
    assert!(!should_defer(Some(21.0 * 60.0), 20, true));
    assert!(!should_defer(Some(20.0 * 60.0), 20, false), "exactly the limit still runs");
    assert!(!should_defer(Some(5.0), 20, false));
}

#[test]
fn a_recording_of_unknown_length_is_treated_as_short() {
    assert!(!should_defer(None, 20, false));
    assert!(!should_defer(Some(f64::NAN), 20, false));
}

#[test]
fn a_zero_limit_defers_everything_by_day() {
    assert!(should_defer(Some(1.0), 0, false));
}

#[test]
fn an_engine_failure_is_retried_twice_and_final_on_the_third_delivery() {
    assert!(!engine_failure_is_final(1));
    assert!(!engine_failure_is_final(2));
    assert!(engine_failure_is_final(3));
    assert!(engine_failure_is_final(5));
    assert!(engine_failure_is_final(i64::MAX), "the night loop's marker");
}

proptest::proptest! {
    #[test]
    fn deferral_is_monotonic_in_the_length(a in 0.0f64..100_000.0, b in 0.0f64..100_000.0, limit in 0u32..600) {
        let (short, long) = if a <= b { (a, b) } else { (b, a) };
        if should_defer(Some(short), limit, false) {
            proptest::prop_assert!(should_defer(Some(long), limit, false));
        }
    }

    #[test]
    fn nothing_is_deferred_at_night(seconds in 0.0f64..1.0e7, limit in 0u32..600) {
        proptest::prop_assert!(!should_defer(Some(seconds), limit, true));
    }
}

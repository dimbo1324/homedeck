use jiff::Timestamp;

use super::is_sleep_gap;

fn at(text: &str) -> Timestamp {
    text.parse().expect("an instant")
}

#[test]
fn a_gap_of_exactly_the_sleep_gap_is_not_a_sleep() {
    assert!(!is_sleep_gap(
        at("2026-05-01T10:00:00Z"),
        at("2026-05-01T10:02:00Z")
    ));
}

#[test]
fn a_gap_longer_than_two_minutes_is_a_sleep() {
    assert!(is_sleep_gap(
        at("2026-05-01T10:00:00Z"),
        at("2026-05-01T10:02:01Z")
    ));
    assert!(is_sleep_gap(
        at("2026-05-01T10:00:00Z"),
        at("2026-05-01T19:12:00Z")
    ));
}

#[test]
fn an_ordinary_tick_is_not_a_sleep() {
    assert!(!is_sleep_gap(
        at("2026-05-01T10:00:00Z"),
        at("2026-05-01T10:00:30Z")
    ));
}

#[test]
fn a_clock_that_moved_backwards_is_not_a_sleep() {
    assert!(!is_sleep_gap(
        at("2026-05-01T10:00:00Z"),
        at("2026-05-01T09:00:00Z")
    ));
}

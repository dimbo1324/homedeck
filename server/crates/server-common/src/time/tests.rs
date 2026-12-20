use jiff::Timestamp;
use jiff::tz::TimeZone;
use pretty_assertions::assert_eq;

use super::*;

fn at(text: &str) -> Timestamp {
    text.parse().unwrap()
}

fn montevideo() -> TimeZone {
    TimeZone::get("America/Montevideo").unwrap()
}

#[test]
fn a_window_inside_a_day() {
    let zone = TimeZone::UTC;
    assert!(in_daily_window(
        at("2026-12-20T02:00:00Z"),
        "01:00-07:00",
        &zone
    ));
    assert!(in_daily_window(
        at("2026-12-20T01:00:00Z"),
        "01:00-07:00",
        &zone
    ));
    assert!(!in_daily_window(
        at("2026-12-20T07:00:00Z"),
        "01:00-07:00",
        &zone
    ));
    assert!(!in_daily_window(
        at("2026-12-20T00:59:59Z"),
        "01:00-07:00",
        &zone
    ));
}

#[test]
fn a_window_may_wrap_midnight() {
    let zone = TimeZone::UTC;
    assert!(in_daily_window(
        at("2026-12-20T23:30:00Z"),
        "22:00-06:00",
        &zone
    ));
    assert!(in_daily_window(
        at("2026-12-20T05:59:00Z"),
        "22:00-06:00",
        &zone
    ));
    assert!(!in_daily_window(
        at("2026-12-20T06:00:00Z"),
        "22:00-06:00",
        &zone
    ));
    assert!(!in_daily_window(
        at("2026-12-20T12:00:00Z"),
        "22:00-06:00",
        &zone
    ));
}

#[test]
fn the_window_is_read_in_the_owners_zone() {
    let zone = montevideo();
    assert!(in_daily_window(
        at("2026-12-20T04:00:00Z"),
        "01:00-07:00",
        &zone
    ));
    assert!(!in_daily_window(
        at("2026-12-20T03:59:00Z"),
        "01:00-07:00",
        &zone
    ));
}

#[test]
fn a_malformed_window_is_never_inside() {
    let zone = TimeZone::UTC;
    for window in ["", "01:00", "25:00-07:00", "01:00-07:61", "a-b", "01-07"] {
        assert!(
            !in_daily_window(at("2026-12-20T02:00:00Z"), window, &zone),
            "{window}"
        );
    }
}

#[test]
fn durations_are_written_for_a_person() {
    assert_eq!(human_duration(0), "0 min");
    assert_eq!(human_duration(59 * 60), "59 min");
    assert_eq!(human_duration(9 * 3600 + 12 * 60), "9 h 12 min");
    assert_eq!(human_duration(90_000), "1 d 1 h");
    assert_eq!(human_duration(-5), "0 min");
}

#[test]
fn a_rendered_instant_carries_its_zone() {
    let shown = display(at("2026-12-20T15:00:05Z"), &montevideo());
    assert!(shown.contains("2026-12-20 12:00:05"), "{shown}");
    assert!(shown.contains("America/Montevideo"), "{shown}");
    assert!(display(at("2026-12-20T15:00:05Z"), &TimeZone::UTC).contains("(UTC)"));
}

#[test]
fn the_local_day_starts_at_local_midnight() {
    assert_eq!(
        local_day_start(at("2026-12-20T15:00:00Z"), &montevideo()),
        at("2026-12-20T03:00:00Z")
    );
}

#[test]
fn days_before_counts_calendar_days() {
    assert_eq!(
        days_before(at("2026-12-20T15:00:00Z"), 7, &montevideo()),
        at("2026-12-13T15:00:00Z")
    );
}

#[test]
fn unix_seconds_become_an_instant() {
    assert_eq!(from_unix(0), Some(Timestamp::UNIX_EPOCH));
    assert_eq!(from_unix(1_700_000_000), Some(at("2023-11-14T22:13:20Z")));
}

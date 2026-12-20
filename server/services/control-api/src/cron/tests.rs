use std::collections::BTreeSet;
use std::str::FromStr;

use jiff::Timestamp;
use jiff::tz::TimeZone;
use proptest::prelude::*;

use super::{CronError, CronSchedule};

fn at(text: &str) -> Timestamp {
    text.parse().expect("a valid instant")
}

fn zone(name: &str) -> TimeZone {
    TimeZone::get(name).expect("a known zone")
}

fn cron(text: &str) -> CronSchedule {
    CronSchedule::from_str(text).expect("a valid expression")
}

#[test]
fn an_expression_needs_exactly_six_fields() {
    assert_eq!(
        CronSchedule::from_str("* * * * *"),
        Err(CronError::FieldCount(5))
    );
    assert_eq!(
        CronSchedule::from_str("* * * * * * *"),
        Err(CronError::FieldCount(7))
    );
    assert_eq!(CronSchedule::from_str(""), Err(CronError::FieldCount(0)));
}

#[test]
fn values_outside_a_fields_range_are_refused() {
    for bad in [
        "60 * * * * *",
        "* 60 * * * *",
        "* * 24 * * *",
        "* * * 0 * *",
        "* * * 32 * *",
        "* * * * 0 *",
        "* * * * 13 *",
        "* * * * * 8",
    ] {
        assert!(
            matches!(CronSchedule::from_str(bad), Err(CronError::Field { .. })),
            "{bad}"
        );
    }
}

#[test]
fn malformed_items_are_refused() {
    for bad in [
        "1,,2 * * * * *",
        "*/0 * * * * *",
        "5-1 * * * * *",
        "foo * * * * *",
        "* * * * xyz *",
        "*/x * * * * *",
        "- * * * * *",
    ] {
        assert!(CronSchedule::from_str(bad).is_err(), "{bad}");
    }
}

#[test]
fn lists_ranges_steps_and_names_are_understood() {
    for good in [
        "0 0 10 * * Sun",
        "*/15 * * * * *",
        "0 0 0 1 jan *",
        "0 0 12 ? * MON-FRI",
        "0,30 0-10/2 * * * *",
        "5/15 * * * * *",
        "0 0 0 1,15 jan,JUL *",
    ] {
        assert!(CronSchedule::from_str(good).is_ok(), "{good}");
    }
}

#[test]
fn day_seven_is_sunday() {
    assert_eq!(cron("0 0 0 * * 7"), cron("0 0 0 * * 0"));
    assert_eq!(cron("0 0 0 * * 7"), cron("0 0 0 * * sun"));
}

#[test]
fn every_second_runs_one_second_later() {
    let utc = TimeZone::UTC;
    assert_eq!(
        cron("* * * * * *").next_after(at("2026-05-01T10:00:00Z"), &utc),
        Some(at("2026-05-01T10:00:01Z"))
    );
}

#[test]
fn a_sub_second_instant_does_not_match_itself() {
    let utc = TimeZone::UTC;
    let next = cron("* * * * * *").next_after(at("2026-05-01T10:00:00.5Z"), &utc);
    assert_eq!(next, Some(at("2026-05-01T10:00:01Z")));
}

#[test]
fn the_weekly_digest_fires_sunday_ten_in_montevideo() {
    let montevideo = zone("America/Montevideo");
    let weekly = cron("0 0 10 * * Sun");
    assert_eq!(
        weekly.next_after(at("2026-12-20T12:59:59Z"), &montevideo),
        Some(at("2026-12-20T13:00:00Z"))
    );
    assert_eq!(
        weekly.next_after(at("2026-12-20T13:00:00Z"), &montevideo),
        Some(at("2026-12-27T13:00:00Z"))
    );
}

#[test]
fn hourly_jobs_move_on_by_an_hour() {
    let utc = TimeZone::UTC;
    let hourly = cron("0 10 * * * *");
    assert_eq!(
        hourly.next_after(at("2026-05-01T10:09:59Z"), &utc),
        Some(at("2026-05-01T10:10:00Z"))
    );
    assert_eq!(
        hourly.next_after(at("2026-05-01T10:10:00Z"), &utc),
        Some(at("2026-05-01T11:10:00Z"))
    );
}

#[test]
fn the_thirty_first_skips_short_months() {
    let utc = TimeZone::UTC;
    assert_eq!(
        cron("0 0 0 31 * *").next_after(at("2026-01-31T00:00:00Z"), &utc),
        Some(at("2026-03-31T00:00:00Z"))
    );
}

#[test]
fn the_twenty_ninth_of_february_waits_for_a_leap_year() {
    let utc = TimeZone::UTC;
    assert_eq!(
        cron("0 0 0 29 2 *").next_after(at("2026-01-01T00:00:00Z"), &utc),
        Some(at("2028-02-29T00:00:00Z"))
    );
}

#[test]
fn restricted_day_of_month_and_day_of_week_match_either() {
    let utc = TimeZone::UTC;
    let either = cron("0 0 0 13 * Fri");
    assert_eq!(
        either.next_after(at("2026-01-01T00:00:00Z"), &utc),
        Some(at("2026-01-02T00:00:00Z"))
    );
    assert_eq!(
        cron("0 0 0 13 * *").next_after(at("2026-01-01T00:00:00Z"), &utc),
        Some(at("2026-01-13T00:00:00Z"))
    );
}

#[test]
fn a_time_in_the_spring_gap_runs_once_shifted_forward() {
    let berlin = zone("Europe/Berlin");
    let daily = cron("0 30 2 * * *");
    let first = daily
        .next_after(at("2026-03-28T12:00:00Z"), &berlin)
        .expect("a next run");
    assert_eq!(first, at("2026-03-29T01:30:00Z"));
    let second = daily.next_after(first, &berlin).expect("a next run");
    assert_eq!(second, at("2026-03-30T00:30:00Z"));
}

#[test]
fn a_time_in_the_autumn_fold_runs_once_at_its_first_occurrence() {
    let berlin = zone("Europe/Berlin");
    let daily = cron("0 30 2 * * *");
    let first = daily
        .next_after(at("2026-10-24T12:00:00Z"), &berlin)
        .expect("a next run");
    assert_eq!(first, at("2026-10-25T00:30:00Z"));
    let second = daily.next_after(first, &berlin).expect("a next run");
    assert_eq!(second, at("2026-10-26T01:30:00Z"));
}

#[test]
fn a_job_after_the_fold_is_not_run_twice() {
    let berlin = zone("Europe/Berlin");
    let hourly = cron("0 0 3 * * *");
    let next = hourly.next_after(at("2026-10-25T00:30:00Z"), &berlin);
    assert_eq!(next, Some(at("2026-10-25T02:00:00Z")));
}

#[test]
fn occurrences_lists_each_run_in_the_window() {
    let utc = TimeZone::UTC;
    let hourly = cron("0 0 * * * *");
    let runs = hourly.occurrences(
        at("2026-05-01T10:00:00Z"),
        at("2026-05-01T15:00:00Z"),
        &utc,
        100,
    );
    assert_eq!(runs.len(), 5);
    assert_eq!(runs.first(), Some(&at("2026-05-01T11:00:00Z")));
    assert_eq!(runs.last(), Some(&at("2026-05-01T15:00:00Z")));
}

#[test]
fn occurrences_respects_its_cap_and_an_empty_window() {
    let utc = TimeZone::UTC;
    let hourly = cron("0 0 * * * *");
    assert_eq!(
        hourly
            .occurrences(
                at("2026-05-01T00:00:00Z"),
                at("2026-05-30T00:00:00Z"),
                &utc,
                7
            )
            .len(),
        7
    );
    assert!(
        hourly
            .occurrences(
                at("2026-05-01T10:00:00Z"),
                at("2026-05-01T10:30:00Z"),
                &utc,
                7
            )
            .is_empty()
    );
}

fn list(values: &BTreeSet<u8>) -> String {
    values
        .iter()
        .map(u8::to_string)
        .collect::<Vec<_>>()
        .join(",")
}

proptest! {
    #[test]
    fn the_next_run_is_strictly_later_and_matches_the_fields(
        seconds in proptest::collection::btree_set(0u8..60, 1..4),
        minutes in proptest::collection::btree_set(0u8..60, 1..4),
        hours in proptest::collection::btree_set(0u8..24, 1..4),
        start in 1_600_000_000i64..1_900_000_000,
        fixed_zone in prop_oneof![Just("UTC"), Just("America/Montevideo")],
    ) {
        let expression = format!("{} {} {} * * *", list(&seconds), list(&minutes), list(&hours));
        let schedule = CronSchedule::from_str(&expression).expect("a valid expression");
        let zone = zone(fixed_zone);
        let after = Timestamp::from_second(start).expect("an instant");
        let next = schedule.next_after(after, &zone).expect("a next run");
        prop_assert!(next > after);
        prop_assert!(next.as_second() - after.as_second() <= 86_401);
        let local = next.to_zoned(zone.clone());
        prop_assert!(seconds.contains(&u8::try_from(local.second()).expect("small")));
        prop_assert!(minutes.contains(&u8::try_from(local.minute()).expect("small")));
        prop_assert!(hours.contains(&u8::try_from(local.hour()).expect("small")));
    }

    #[test]
    fn a_daily_job_is_strictly_later_and_within_two_days_in_zones_with_daylight_saving(
        hour in 0u8..24,
        minute in 0u8..60,
        start in 1_600_000_000i64..1_900_000_000,
        name in prop_oneof![Just("Europe/Berlin"), Just("America/New_York"), Just("Australia/Sydney")],
    ) {
        let schedule = CronSchedule::from_str(&format!("0 {minute} {hour} * * *")).expect("a valid expression");
        let zone = zone(name);
        let after = Timestamp::from_second(start).expect("an instant");
        let next = schedule.next_after(after, &zone).expect("a next run");
        prop_assert!(next > after);
        prop_assert!(next.as_second() - after.as_second() <= 2 * 86_400);
        let again = schedule.next_after(next, &zone).expect("a next run");
        prop_assert!(again > next);
    }

    #[test]
    fn occurrences_are_sorted_and_inside_the_window(start in 1_600_000_000i64..1_900_000_000, span in 1i64..400_000) {
        let schedule = CronSchedule::from_str("0 */7 * * * *").expect("a valid expression");
        let zone = TimeZone::UTC;
        let from = Timestamp::from_second(start).expect("an instant");
        let until = Timestamp::from_second(start + span).expect("an instant");
        let runs = schedule.occurrences(from, until, &zone, 10_000);
        prop_assert!(runs.windows(2).all(|pair| pair[0] < pair[1]));
        prop_assert!(runs.iter().all(|run| *run > from && *run <= until));
    }
}

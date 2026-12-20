use jiff::Timestamp;
use jiff::civil::date;

use super::*;

#[test]
fn a_sunday_belongs_to_the_week_that_started_the_monday_before() {
    assert_eq!(week_start(date(2026, 12, 20)).unwrap(), date(2026, 12, 14));
}

#[test]
fn a_monday_starts_its_own_week() {
    assert_eq!(week_start(date(2026, 12, 14)).unwrap(), date(2026, 12, 14));
}

#[test]
fn a_week_across_a_year_boundary_starts_in_the_old_year() {
    assert_eq!(week_start(date(2027, 1, 1)).unwrap(), date(2026, 12, 28));
}

#[test]
fn months_roll_over_the_year() {
    assert_eq!(next_month(date(2026, 12, 1)).unwrap(), date(2027, 1, 1));
    assert_eq!(next_month(date(2028, 2, 1)).unwrap(), date(2028, 3, 1));
}

#[test]
fn equal_periods_of_seven_days_tile_without_gaps() {
    let mut start = week_start(date(2026, 12, 20)).unwrap();
    for _ in 0..8 {
        let next = add_days(start, 7).unwrap();
        assert_eq!(week_start(next).unwrap(), next);
        assert_eq!((next - start).get_days(), 7);
        start = next;
    }
}

#[test]
fn the_utc_day_and_its_start_agree() {
    let at: Timestamp = "2026-12-20T23:59:59Z".parse().unwrap();
    let day = utc_day(at);
    assert_eq!(day, date(2026, 12, 20));
    let start = day_start(day).unwrap();
    assert_eq!(start, "2026-12-20T00:00:00Z".parse::<Timestamp>().unwrap());
    assert_eq!(utc_day(start), day);
}

#[test]
fn a_time_just_after_midnight_utc_is_the_next_day() {
    let at: Timestamp = "2026-12-21T00:00:01Z".parse().unwrap();
    assert_eq!(utc_day(at), date(2026, 12, 21));
}

#[test]
fn whole_seconds_drops_the_fraction() {
    let at = Timestamp::new(1_800_000_000, 999_000_000).unwrap();
    assert_eq!(whole_seconds(at).as_second(), 1_800_000_000);
    assert_eq!(whole_seconds(at).subsec_nanosecond(), 0);
}

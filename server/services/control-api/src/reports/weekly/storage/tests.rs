use pretty_assertions::assert_eq;
use proptest::prelude::*;

use super::*;

fn sample(day: &str, subject: &str, bytes: i64) -> SampleRow {
    SampleRow {
        day: day.to_string(),
        subject: subject.to_string(),
        bytes,
    }
}

fn december(day: u32) -> String {
    format!("2026-12-{day:02}")
}

fn free_series(volume: &str, points: &[(u32, i64)]) -> Vec<SampleRow> {
    points
        .iter()
        .map(|(day, bytes)| sample(&december(*day), &format!("free:{volume}"), *bytes))
        .collect()
}

#[test]
fn a_day_is_counted_from_the_epoch() {
    for (day, expected) in [
        ("1970-01-01", Some(0)),
        ("1970-01-02", Some(1)),
        ("1969-12-31", Some(-1)),
        ("2026-12-01", Some(20_788)),
        ("2026-12-21", Some(20_808)),
        ("2024-02-29", Some(19_782)),
        ("2026-13-01", None),
        ("2026-02-30", None),
        ("nonsense", None),
        ("", None),
    ] {
        assert_eq!(day_number(day), expected, "{day}");
    }
}

#[test]
fn messages_are_compared_with_the_average_of_the_four_weeks_before() {
    let lines = growth(&[], &[120, 100, 100, 80, 120]);
    assert_eq!(
        lines,
        vec![GrowthLine {
            subject: "messages_per_week".into(),
            current: 120,
            previous: Some(100),
            change_percent: Some(20.0),
        }]
    );
}

#[test]
fn with_no_earlier_weeks_or_only_empty_ones_there_is_nothing_to_compare() {
    for weeks in [&[5_i64][..], &[5, 0, 0, 0, 0][..]] {
        let lines = growth(&[], weeks);
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].current, 5);
        assert_eq!(lines[0].previous, None);
        assert_eq!(lines[0].change_percent, None);
    }
    assert!(growth(&[], &[]).is_empty());
}

#[test]
fn a_fall_in_messages_is_a_negative_change() {
    let lines = growth(&[], &[40, 100, 100, 100, 100]);
    assert_eq!(lines[0].change_percent, Some(-60.0));
}

#[test]
fn a_size_is_compared_with_the_newest_sample_a_week_or_more_older_than_the_latest() {
    let samples = vec![
        sample("2026-12-11", "size:database", 100),
        sample("2026-12-14", "size:database", 200),
        sample("2026-12-18", "size:database", 300),
        sample("2026-12-21", "size:database", 400),
    ];
    let lines = growth(&samples, &[]);
    assert_eq!(
        lines,
        vec![GrowthLine {
            subject: "database".into(),
            current: 400,
            previous: Some(200),
            change_percent: Some(100.0),
        }]
    );
}

#[test]
fn a_size_with_no_week_old_sample_has_no_comparison() {
    let samples = vec![
        sample("2026-12-18", "size:backups", 300),
        sample("2026-12-21", "size:backups", 400),
    ];
    let lines = growth(&samples, &[]);
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0].subject, "backups");
    assert_eq!(lines[0].current, 400);
    assert_eq!(lines[0].previous, None);
    assert_eq!(lines[0].change_percent, None);
}

#[test]
fn a_size_that_was_zero_a_week_ago_has_no_percentage() {
    let samples = vec![
        sample("2026-12-14", "size:archive", 0),
        sample("2026-12-21", "size:archive", 400),
    ];
    let lines = growth(&samples, &[]);
    assert_eq!(lines[0].previous, Some(0));
    assert_eq!(lines[0].change_percent, None);
}

#[test]
fn the_growth_lines_come_in_a_fixed_order_and_skip_what_was_never_measured() {
    let samples = vec![
        sample("2026-12-21", "size:backups", 1),
        sample("2026-12-21", "size:database", 1),
        sample("2026-12-21", "size:exports", 1),
        sample("2026-12-21", "free:archive", 1),
    ];
    let subjects: Vec<String> = growth(&samples, &[1, 1])
        .into_iter()
        .map(|line| line.subject)
        .collect();
    assert_eq!(subjects, ["messages_per_week", "database", "backups"]);
}

#[test]
fn samples_out_of_order_or_with_a_broken_day_are_still_read_by_their_day() {
    let samples = vec![
        sample("2026-12-21", "size:database", 400),
        sample("garbage", "size:database", 9_999),
        sample("2026-12-14", "size:database", 200),
    ];
    let lines = growth(&samples, &[]);
    assert_eq!(lines[0].current, 400);
    assert_eq!(lines[0].previous, Some(200));
}

#[test]
fn too_few_points_or_too_short_a_span_forecast_nothing() {
    assert_eq!(lost_per_day(&[]), None);
    assert_eq!(lost_per_day(&[(0, 100), (5, 50)]), None);
    assert_eq!(lost_per_day(&[(0, 100), (1, 90), (2, 80)]), None);
    assert!(lost_per_day(&[(0, 100), (1, 90), (3, 70)]).is_some());
}

#[test]
fn free_space_lost_at_a_steady_rate_is_that_rate() {
    let lost = lost_per_day(&[(10, 1000), (11, 900), (12, 800), (13, 700)]).expect("a rate");
    assert_eq!(lost, 100.0);
}

#[test]
fn free_space_that_grows_is_a_negative_loss_and_a_flat_one_is_zero() {
    let growing = lost_per_day(&[(0, 100), (1, 150), (2, 200), (3, 250)]).expect("a rate");
    assert_eq!(growing, -50.0);
    let flat = lost_per_day(&[(0, 100), (1, 100), (2, 100), (3, 100)]).expect("a rate");
    assert_eq!(flat, 0.0);
}

#[test]
fn a_volume_losing_a_hundred_bytes_a_day_with_seven_hundred_left_has_seven_days() {
    let samples = free_series("archive", &[(1, 1000), (2, 900), (3, 800), (4, 700)]);
    assert_eq!(
        forecasts(&samples),
        vec![DiskForecast {
            volume: "archive".into(),
            free_bytes: 700,
            lost_per_day: 100,
            days_left: Some(7),
        }]
    );
}

#[test]
fn the_days_left_are_rounded_up() {
    let samples = free_series("archive", &[(1, 1050), (2, 950), (3, 850), (4, 750)]);
    assert_eq!(forecasts(&samples)[0].days_left, Some(8));
}

#[test]
fn a_volume_that_gains_or_holds_its_space_is_never_forecast_to_fill() {
    let gaining = free_series("a", &[(1, 100), (2, 150), (3, 200), (4, 250)]);
    let holding = free_series("b", &[(1, 100), (2, 100), (3, 100), (4, 100)]);
    let mut samples = gaining;
    samples.extend(holding);
    let found = forecasts(&samples);
    assert_eq!(found.len(), 2);
    assert_eq!(found[0].volume, "a");
    assert_eq!(found[0].lost_per_day, -50);
    assert_eq!(found[0].days_left, None);
    assert_eq!(found[1].volume, "b");
    assert_eq!(found[1].lost_per_day, 0);
    assert_eq!(found[1].days_left, None);
}

#[test]
fn a_forecast_is_capped_at_ten_years() {
    let samples = free_series(
        "archive",
        &[
            (1, 1_000_000_000_000),
            (2, 999_999_999_999),
            (3, 999_999_999_998),
            (4, 999_999_999_997),
        ],
    );
    assert_eq!(forecasts(&samples)[0].days_left, Some(3650));
}

#[test]
fn only_free_space_samples_make_a_forecast_and_each_volume_has_its_own() {
    let mut samples = free_series("archive+backups", &[(1, 400), (2, 300), (3, 200), (4, 100)]);
    samples.extend(free_series("models", &[(1, 50), (2, 50)]));
    samples.extend(vec![
        sample("2026-12-01", "total:archive+backups", 1000),
        sample("2026-12-02", "size:archive", 10),
        sample("2026-12-03", "size:archive", 20),
        sample("2026-12-04", "size:archive", 30),
        sample("2026-12-05", "size:archive", 40),
    ]);
    let found = forecasts(&samples);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].volume, "archive+backups");
    assert_eq!(found[0].days_left, Some(1));
}

#[test]
fn a_negative_free_reading_counts_as_nothing_left() {
    let samples = free_series("archive", &[(1, 30), (2, 20), (3, 10), (4, -5)]);
    let found = forecasts(&samples);
    assert_eq!(found[0].free_bytes, 0);
    assert_eq!(found[0].days_left, Some(0));
}

#[test]
fn samples_given_out_of_order_are_sorted_by_day() {
    let samples = free_series("archive", &[(4, 700), (1, 1000), (3, 800), (2, 900)]);
    let found = forecasts(&samples);
    assert_eq!(found[0].free_bytes, 700);
    assert_eq!(found[0].lost_per_day, 100);
}

proptest! {
    #[test]
    fn a_straight_line_gives_back_its_slope(
        slope in -5_000i64..5_000,
        days in 4usize..40,
        start in 1_000_000_000i64..2_000_000_000,
        first_day in 0i64..30_000,
    ) {
        let points: Vec<(i64, i64)> = (0..days as i64)
            .map(|index| (first_day + index, start - slope * index))
            .collect();
        let lost = lost_per_day(&points).expect("a rate");
        prop_assert!((lost - slope as f64).abs() < 1e-3, "{lost} vs {slope}");
    }

    #[test]
    fn days_left_exist_exactly_when_space_is_being_lost_and_stay_within_the_cap(
        slope in -500i64..500,
        days in 4u32..25,
    ) {
        let start = 1_000_000_i64;
        let samples: Vec<SampleRow> = (0..days)
            .map(|index| {
                sample(&december(index + 1), "free:v", (start - slope * i64::from(index)).max(0))
            })
            .collect();
        let found = forecasts(&samples);
        prop_assert_eq!(found.len(), 1);
        if let Some(left) = found[0].days_left {
            prop_assert!(found[0].lost_per_day >= 0);
            prop_assert!(f64::from(left) <= FORECAST_CAP_DAYS);
        }
    }

    #[test]
    fn consecutive_days_are_consecutive_numbers(day in 1u32..28) {
        let this = day_number(&december(day)).expect("a day");
        let next = day_number(&december(day + 1)).expect("a day");
        prop_assert_eq!(next - this, 1);
    }

    #[test]
    fn a_change_in_percent_is_exact_for_whole_changes(
        previous in 1i64..1_000_000,
        factor in 0i64..10,
    ) {
        let current = previous * factor;
        let percent = change_percent(current, Some(previous)).expect("a change");
        prop_assert!((percent - (factor as f64 - 1.0) * 100.0).abs() < 1e-6);
        prop_assert_eq!(change_percent(current, Some(0)), None);
        prop_assert_eq!(change_percent(current, None), None);
    }
}

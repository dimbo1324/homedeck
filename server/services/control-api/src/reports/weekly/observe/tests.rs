use jiff::Timestamp;
use server_common::api::RatingsWeek;

use super::*;
use crate::reports::weekly::ratings::share;

fn report(ratings: RatingsWeek) -> WeeklyReport {
    WeeklyReport {
        at: Timestamp::UNIX_EPOCH,
        week_from: Timestamp::UNIX_EPOCH,
        week_to: Timestamp::UNIX_EPOCH,
        history_days: 30,
        enough_history: true,
        slowest: Vec::new(),
        slower: Vec::new(),
        failures: Vec::new(),
        new_failures: Vec::new(),
        tools: Default::default(),
        commands: Default::default(),
        presets: Default::default(),
        models: Vec::new(),
        ratings,
        growth: Vec::new(),
        disk_forecasts: Vec::new(),
        observations: Vec::new(),
    }
}

fn ratings(up: i64, down: i64, previous_up: i64, previous_down: i64) -> RatingsWeek {
    RatingsWeek {
        up,
        down,
        good_percent: share(up, down),
        previous_up,
        previous_down,
        previous_good_percent: share(previous_up, previous_down),
        ..RatingsWeek::default()
    }
}

fn worse(report: &WeeklyReport) -> Option<f64> {
    observe(report)
        .into_iter()
        .find(|finding| finding.code == code::ANSWERS_RATED_WORSE)
        .and_then(|finding| finding.value)
}

#[test]
fn a_fall_in_the_good_share_is_named_with_its_size_in_points() {
    assert_eq!(worse(&report(ratings(5, 5, 9, 1))), Some(40.0));
}

#[test]
fn a_small_fall_or_a_rise_is_not_worth_a_line() {
    assert_eq!(worse(&report(ratings(8, 2, 9, 1))), None);
    assert_eq!(worse(&report(ratings(9, 1, 5, 5))), None);
}

#[test]
fn too_few_ratings_in_either_week_say_nothing() {
    assert_eq!(worse(&report(ratings(1, 3, 9, 1))), None);
    assert_eq!(worse(&report(ratings(5, 5, 2, 0))), None);
    assert_eq!(worse(&report(ratings(0, 0, 0, 0))), None);
}

use jiff::Timestamp;
use server_common::events::PeriodJob;

use super::*;

fn now() -> Timestamp {
    Timestamp::from_second(1_800_000_000).unwrap()
}

#[test]
fn no_period_means_the_last_day_week_and_month_ending_now() {
    let windows = windows_for(&PeriodJob::default(), now());
    let lengths: Vec<i64> = windows
        .iter()
        .map(|w| (w.to.as_second() - w.from.as_second()) / 86_400)
        .collect();
    assert_eq!(lengths, vec![1, 7, 30]);
    assert!(windows.iter().all(|w| w.to == now()));
}

#[test]
fn an_explicit_period_is_the_only_window() {
    let job = PeriodJob {
        from: Some(Timestamp::from_second(1_700_000_000).unwrap()),
        to: Some(Timestamp::from_second(1_700_086_400).unwrap()),
        requested_by: "cli".to_string(),
    };
    let windows = windows_for(&job, now());
    assert_eq!(windows.len(), 1);
    assert_eq!(windows[0].from.as_second(), 1_700_000_000);
}

#[test]
fn a_missing_start_defaults_to_a_week_before_the_end() {
    let job = PeriodJob {
        from: None,
        to: Some(now()),
        requested_by: String::new(),
    };
    let windows = windows_for(&job, now());
    assert_eq!(
        (windows[0].to.as_second() - windows[0].from.as_second()) / 86_400,
        7
    );
}

#[test]
fn a_missing_end_defaults_to_now_and_a_reversed_period_gives_nothing() {
    let job = PeriodJob {
        from: Some(Timestamp::from_second(1_790_000_000).unwrap()),
        to: None,
        requested_by: String::new(),
    };
    assert_eq!(windows_for(&job, now())[0].to, now());
    let reversed = PeriodJob {
        from: Some(now()),
        to: Some(Timestamp::from_second(1_700_000_000).unwrap()),
        requested_by: String::new(),
    };
    assert!(windows_for(&reversed, now()).is_empty());
}

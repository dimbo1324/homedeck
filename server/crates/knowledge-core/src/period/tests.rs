use jiff::Timestamp;
use jiff::tz::TimeZone;
use pretty_assertions::assert_eq;

use super::*;

fn now() -> Timestamp {
    "2026-12-20T15:00:00Z".parse().unwrap()
}

fn zone() -> TimeZone {
    TimeZone::get("America/Montevideo").unwrap()
}

#[test]
fn the_last_days_end_now_and_start_that_many_days_back() {
    let period = last_days(3, now());
    assert_eq!(period.to, now());
    assert_eq!(
        period.from,
        "2026-12-17T15:00:00Z".parse::<Timestamp>().unwrap()
    );
    assert_eq!(period.label, "last 3 days");
}

#[test]
fn shorthands_are_week_day_and_month_in_three_languages() {
    for word in ["", "week", "неделя", "semana"] {
        assert_eq!(
            resolve_shorthand(word, now(), &zone()).unwrap(),
            last_days(7, now()),
            "{word}"
        );
    }
    for word in ["day", "день", "dia", "día"] {
        assert_eq!(
            resolve_shorthand(word, now(), &zone()).unwrap(),
            last_days(1, now()),
            "{word}"
        );
    }
    for word in ["month", "месяц", "mes"] {
        assert_eq!(
            resolve_shorthand(word, now(), &zone()).unwrap(),
            last_days(30, now()),
            "{word}"
        );
    }
}

#[test]
fn shorthands_ignore_case_and_padding() {
    assert_eq!(
        resolve_shorthand("  WEEK ", now(), &zone()).unwrap(),
        last_days(7, now())
    );
}

#[test]
fn words_in_three_languages_resolve_to_a_range_before_now() {
    for words in ["last week", "прошлая неделя", "desde octubre", "last month"] {
        let period = resolve_period(words, now(), &zone()).unwrap_or_else(|| panic!("{words}"));
        assert!(period.from < period.to, "{words}");
        assert!(period.to <= now(), "{words}");
        assert!(!period.label.is_empty(), "{words}");
    }
}

#[test]
fn an_explicit_range_resolves_to_its_dates() {
    let period = resolve_period("2026-11-01..2026-11-10", now(), &zone()).unwrap();
    assert!(period.from < period.to);
    assert!(period.from < "2026-11-02T12:00:00Z".parse::<Timestamp>().unwrap());
    assert!(period.to > "2026-11-09T12:00:00Z".parse::<Timestamp>().unwrap());
}

#[test]
fn words_that_are_not_a_period_are_none() {
    assert!(resolve_period("banana split", now(), &zone()).is_none());
    assert!(resolve_shorthand("banana split", now(), &zone()).is_none());
}

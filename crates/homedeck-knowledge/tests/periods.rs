//! The table of `fixtures/periods.tsv`: an expression, a "now", a zone and the bounds.

use homedeck_chats::UtcSeconds;
use homedeck_knowledge::period::{PeriodContext, ResolvedPeriod, resolve};
use jiff::civil::DateTime;
use jiff::tz::TimeZone;

fn at(local: &str, zone: &str) -> UtcSeconds {
    let zone = TimeZone::get(zone).expect("a zone");
    let moment: DateTime = local.parse().expect("a local time");
    UtcSeconds(
        moment
            .to_zoned(zone)
            .expect("in range")
            .timestamp()
            .as_second(),
    )
}

fn resolve_at(now: &str, zone: &str, text: &str) -> Option<ResolvedPeriod> {
    let context = PeriodContext::in_zone(at(now, zone), zone).expect("a zone");
    resolve(text, &context)
}

fn rows() -> Vec<Vec<&'static str>> {
    include_str!("fixtures/periods.tsv")
        .lines()
        .filter(|line| !line.starts_with('#') && !line.is_empty())
        .map(|line| line.split('\t').collect())
        .collect()
}

#[test]
fn every_documented_expression_resolves_in_russian_english_and_spanish() {
    let rows = rows();
    assert!(rows.len() > 70, "the table was read");
    for row in rows {
        let [now, zone, text, since, until] = row[..] else {
            panic!("a broken row: {row:?}");
        };
        let found = resolve_at(now, zone, text);
        let Some(found) = found else {
            assert_eq!(since, "-", "{text} at {now} was not understood");
            continue;
        };
        assert_ne!(since, "-", "{text} was understood as {}", found.label);
        assert_eq!(
            found.since,
            at(since, zone),
            "{text} at {now}: {}",
            found.label
        );
        assert_eq!(
            found.until,
            at(until, zone),
            "{text} at {now}: {}",
            found.label
        );
        assert_eq!(found.time_zone, zone);
        assert_eq!(found.source, text);
    }
}

#[test]
fn last_week_and_the_previous_calendar_week_differ() {
    let now = "2026-12-11T14:10:00";
    let zone = "America/Montevideo";
    let rolling = resolve_at(now, zone, "the past week").expect("understood");
    let calendar = resolve_at(now, zone, "last week").expect("understood");
    assert_eq!(rolling.until.0 - rolling.since.0, 7 * 86_400);
    assert_eq!(rolling.until, at(now, zone));
    assert_eq!(calendar.until, at("2026-12-07T00:00:00", zone));
    assert_ne!(rolling.since, calendar.since);
}

#[test]
fn the_result_does_not_depend_on_the_machine_time_zone() {
    let now = at("2026-12-11T23:30:00", "America/Montevideo");
    let day = |zone: &str| {
        let context = PeriodContext::in_zone(now, zone).expect("a zone");
        resolve("today", &context).expect("understood").since
    };
    assert_eq!(
        day("America/Montevideo"),
        at("2026-12-11T00:00:00", "America/Montevideo")
    );
    assert_eq!(day("Asia/Tokyo"), at("2026-12-12T00:00:00", "Asia/Tokyo"));
}

#[test]
fn a_dst_change_inside_the_period_keeps_local_midnights() {
    let zone = "Europe/Madrid";
    let week = resolve_at("2026-10-26T10:00:00", zone, "last week").expect("understood");
    assert_eq!(week.until.0 - week.since.0, 7 * 86_400 + 3600);
    assert_eq!(
        week.label,
        "2026-10-19 00:00:00 (UTC+02:00) \u{2013} 2026-10-26 00:00:00 (UTC+01:00)"
    );
    let day = resolve_at("2026-03-30T10:00:00", zone, "yesterday").expect("understood");
    assert_eq!(day.until.0 - day.since.0, 23 * 3600);
    assert_eq!(
        day.label,
        "2026-03-29 00:00:00 (UTC+01:00) \u{2013} 2026-03-30 00:00:00 (UTC+02:00)"
    );
}

#[test]
fn an_unrecognized_period_returns_none() {
    for text in [
        "",
        "   ",
        "banks",
        "last",
        "to",
        "7",
        "in 2 of",
        "yesterday today",
    ] {
        assert_eq!(
            resolve_at("2026-12-11T14:10:00", "UTC", text),
            None,
            "{text}"
        );
    }
}

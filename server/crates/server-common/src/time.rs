//! Time (spec §9.2.10): UTC in storage, the owner's zone only in schedules and in what a
//! person reads. Every rendered instant carries its zone (`.ai/universal/09`).

use jiff::tz::TimeZone;
use jiff::{Span, Timestamp, Zoned};

pub fn now() -> Timestamp {
    Timestamp::now()
}

/// Seconds since the epoch, as the archive stores them, to a timestamp.
pub fn from_unix(seconds: i64) -> Option<Timestamp> {
    Timestamp::from_second(seconds).ok()
}

/// `2026-12-20 15:04:05 -03 (America/Montevideo)`: for a person, never for storage.
pub fn display(at: Timestamp, zone: &TimeZone) -> String {
    let zoned = at.to_zoned(zone.clone());
    let name = zone.iana_name().unwrap_or("UTC");
    format!("{} ({name})", zoned.strftime("%Y-%m-%d %H:%M:%S %Z"))
}

/// A duration such as `9 h 12 min`, for the wake-up summary.
pub fn human_duration(seconds: i64) -> String {
    let seconds = seconds.max(0);
    let days = seconds / 86_400;
    let hours = (seconds % 86_400) / 3600;
    let minutes = (seconds % 3600) / 60;
    match (days, hours, minutes) {
        (0, 0, m) => format!("{m} min"),
        (0, h, m) => format!("{h} h {m} min"),
        (d, h, _) => format!("{d} d {h} h"),
    }
}

/// The start of the owner's day containing `at`, as an instant.
pub fn local_day_start(at: Timestamp, zone: &TimeZone) -> Timestamp {
    let zoned: Zoned = at.to_zoned(zone.clone());
    zoned
        .start_of_day()
        .map(|start| start.timestamp())
        .unwrap_or(at)
}

/// `at` minus whole days, by the calendar of the owner's zone (daylight saving aware).
pub fn days_before(at: Timestamp, days: i64, zone: &TimeZone) -> Timestamp {
    let zoned = at.to_zoned(zone.clone());
    zoned
        .checked_sub(Span::new().days(days))
        .map(|earlier| earlier.timestamp())
        .unwrap_or(at)
}

/// Whether `at` falls in a daily window `HH:MM-HH:MM` of the owner's zone; a window may
/// wrap midnight (`01:00-07:00`, `22:00-06:00`). A malformed window is never "inside".
pub fn in_daily_window(at: Timestamp, window: &str, zone: &TimeZone) -> bool {
    let Some((start, end)) = parse_window(window) else {
        return false;
    };
    let zoned = at.to_zoned(zone.clone());
    let minute = i32::from(zoned.hour()) * 60 + i32::from(zoned.minute());
    if start <= end {
        (start..end).contains(&minute)
    } else {
        minute >= start || minute < end
    }
}

fn parse_window(window: &str) -> Option<(i32, i32)> {
    let (start, end) = window.split_once('-')?;
    Some((parse_hhmm(start.trim())?, parse_hhmm(end.trim())?))
}

fn parse_hhmm(text: &str) -> Option<i32> {
    let (hours, minutes) = text.split_once(':')?;
    let hours: i32 = hours.parse().ok()?;
    let minutes: i32 = minutes.parse().ok()?;
    ((0..24).contains(&hours) && (0..60).contains(&minutes)).then_some(hours * 60 + minutes)
}

#[cfg(test)]
mod tests;

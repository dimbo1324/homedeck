//! A six-field cron expression (`sec min hour day-of-month month day-of-week`), evaluated in
//! the owner's zone with `jiff`.
//!
//! Lists (`1,15`), ranges (`1-5`), steps (`*/10`, `0-30/5`, `5/15`), `*` and `?`, month names
//! and day names are understood. As in Vixie cron, when both day-of-month and day-of-week are
//! restricted a day matches if either does. A time that falls in a daylight-saving gap runs
//! once, shifted forward; a time that falls in a fold runs once, at its first occurrence.

use std::str::FromStr;

use jiff::civil::{Date, DateTime};
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};

const MONTHS: [(&str, u8); 12] = [
    ("jan", 1),
    ("feb", 2),
    ("mar", 3),
    ("apr", 4),
    ("may", 5),
    ("jun", 6),
    ("jul", 7),
    ("aug", 8),
    ("sep", 9),
    ("oct", 10),
    ("nov", 11),
    ("dec", 12),
];
const DAYS: [(&str, u8); 7] = [
    ("sun", 0),
    ("mon", 1),
    ("tue", 2),
    ("wed", 3),
    ("thu", 4),
    ("fri", 5),
    ("sat", 6),
];
const SEARCH_DAYS: usize = 366 * 8;
const DST_RETRIES: usize = 16;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub(crate) enum CronError {
    #[error(
        "a cron expression has 6 fields (sec min hour day-of-month month day-of-week), found {0}"
    )]
    FieldCount(usize),
    #[error("{field}: {reason}")]
    Field { field: &'static str, reason: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CronSchedule {
    seconds: u64,
    minutes: u64,
    hours: u64,
    days_of_month: u64,
    months: u64,
    days_of_week: u64,
    any_day_of_month: bool,
    any_day_of_week: bool,
}

impl FromStr for CronSchedule {
    type Err = CronError;

    fn from_str(expression: &str) -> Result<Self, Self::Err> {
        let fields: Vec<&str> = expression.split_whitespace().collect();
        let [seconds, minutes, hours, days_of_month, months, days_of_week] = fields.as_slice()
        else {
            return Err(CronError::FieldCount(fields.len()));
        };
        let mut week = parse_field(days_of_week, "day-of-week", 0, 7, &DAYS)?;
        if week & (1 << 7) != 0 {
            week = (week & !(1 << 7)) | 1;
        }
        Ok(Self {
            seconds: parse_field(seconds, "seconds", 0, 59, &[])?,
            minutes: parse_field(minutes, "minutes", 0, 59, &[])?,
            hours: parse_field(hours, "hours", 0, 23, &[])?,
            days_of_month: parse_field(days_of_month, "day-of-month", 1, 31, &[])?,
            months: parse_field(months, "month", 1, 12, &MONTHS)?,
            days_of_week: week,
            any_day_of_month: is_wildcard(days_of_month),
            any_day_of_week: is_wildcard(days_of_week),
        })
    }
}

impl CronSchedule {
    /// The first matching instant strictly after `after`.
    pub(crate) fn next_after(&self, after: Timestamp, zone: &TimeZone) -> Option<Timestamp> {
        let start = Timestamp::from_second(after.as_second().checked_add(1)?).ok()?;
        let mut civil = start.to_zoned(zone.clone()).datetime();
        for _ in 0..DST_RETRIES {
            let candidate = self.next_civil(civil)?;
            let instant = zone
                .to_ambiguous_zoned(candidate)
                .compatible()
                .ok()?
                .timestamp();
            if instant > after {
                return Some(instant);
            }
            civil = candidate.checked_add(SignedDuration::from_secs(1)).ok()?;
        }
        None
    }

    /// Every matching instant in `(after, until]`, at most `cap` of them (the earliest).
    pub(crate) fn occurrences(
        &self,
        after: Timestamp,
        until: Timestamp,
        zone: &TimeZone,
        cap: usize,
    ) -> Vec<Timestamp> {
        let mut found = Vec::new();
        let mut cursor = after;
        while found.len() < cap {
            match self.next_after(cursor, zone) {
                Some(next) if next <= until => {
                    found.push(next);
                    cursor = next;
                }
                _ => break,
            }
        }
        found
    }

    fn next_civil(&self, start: DateTime) -> Option<DateTime> {
        let start_date = start.date();
        let mut date = start_date;
        for _ in 0..SEARCH_DAYS {
            if self.matches_date(date) {
                let from = if date == start_date {
                    (start.hour(), start.minute(), start.second())
                } else {
                    (0, 0, 0)
                };
                if let Some((hour, minute, second)) = self.next_time(from) {
                    return DateTime::new(
                        date.year(),
                        date.month(),
                        date.day(),
                        hour,
                        minute,
                        second,
                        0,
                    )
                    .ok();
                }
            }
            date = date.tomorrow().ok()?;
        }
        None
    }

    fn matches_date(&self, date: Date) -> bool {
        if !has(self.months, date.month()) {
            return false;
        }
        let in_month = has(self.days_of_month, date.day());
        let in_week = has(self.days_of_week, date.weekday().to_sunday_zero_offset());
        match (self.any_day_of_month, self.any_day_of_week) {
            (true, true) => true,
            (true, false) => in_week,
            (false, true) => in_month,
            (false, false) => in_month || in_week,
        }
    }

    fn next_time(&self, from: (i8, i8, i8)) -> Option<(i8, i8, i8)> {
        for hour in from.0..24 {
            if !has(self.hours, hour) {
                continue;
            }
            let first_minute = if hour == from.0 { from.1 } else { 0 };
            for minute in first_minute..60 {
                if !has(self.minutes, minute) {
                    continue;
                }
                let first_second = if hour == from.0 && minute == from.1 {
                    from.2
                } else {
                    0
                };
                for second in first_second..60 {
                    if has(self.seconds, second) {
                        return Some((hour, minute, second));
                    }
                }
            }
        }
        None
    }
}

fn has(mask: u64, value: i8) -> bool {
    u32::try_from(value).is_ok_and(|bit| (mask >> bit) & 1 == 1)
}

fn is_wildcard(spec: &str) -> bool {
    spec.starts_with('*') || spec == "?"
}

fn parse_field(
    spec: &str,
    field: &'static str,
    min: u8,
    max: u8,
    names: &[(&str, u8)],
) -> Result<u64, CronError> {
    let fail = |reason: String| CronError::Field { field, reason };
    let value_of = |token: &str| -> Result<u8, CronError> {
        let lowered = token.to_ascii_lowercase();
        if let Some((_, value)) = names.iter().find(|(name, _)| *name == lowered) {
            return Ok(*value);
        }
        lowered
            .parse::<u8>()
            .map_err(|_| fail(format!("`{token}` is not a number or a name")))
    };

    let mut mask = 0u64;
    for part in spec.split(',') {
        if part.is_empty() {
            return Err(fail("empty list item".to_string()));
        }
        let (range, step) = match part.split_once('/') {
            Some((range, step)) => {
                let step: u8 = step
                    .parse()
                    .map_err(|_| fail(format!("`{step}` is not a valid step")))?;
                if step == 0 {
                    return Err(fail("a step must be at least 1".to_string()));
                }
                (range, Some(step))
            }
            None => (part, None),
        };
        let (low, high) = if range == "*" || range == "?" {
            (min, max)
        } else if let Some((from, to)) = range.split_once('-') {
            (value_of(from)?, value_of(to)?)
        } else {
            let single = value_of(range)?;
            if step.is_some() {
                (single, max)
            } else {
                (single, single)
            }
        };
        if low < min || high > max || low > high {
            return Err(fail(format!("`{part}` is outside {min}-{max}")));
        }
        let step = u16::from(step.unwrap_or(1));
        let mut value = u16::from(low);
        while value <= u16::from(high) {
            mask |= 1u64 << value;
            value += step;
        }
    }
    Ok(mask)
}

#[cfg(test)]
mod tests;

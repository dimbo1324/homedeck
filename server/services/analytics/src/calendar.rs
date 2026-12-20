//! Days, weeks and months of the counters. Everything is UTC: the counters are storage, and
//! the owner's zone is only for what a person reads.

use jiff::civil::Date;
use jiff::tz::TimeZone;
use jiff::{Span, Timestamp};

use crate::error::{AnalyticsError, Result};

pub fn utc_day(at: Timestamp) -> Date {
    at.to_zoned(TimeZone::UTC).date()
}

pub fn day_start(day: Date) -> Result<Timestamp> {
    Ok(day
        .to_zoned(TimeZone::UTC)
        .map_err(AnalyticsError::period)?
        .timestamp())
}

pub fn add_days(day: Date, days: i64) -> Result<Date> {
    day.checked_add(Span::new().days(days))
        .map_err(AnalyticsError::period)
}

pub fn week_start(day: Date) -> Result<Date> {
    add_days(day, -i64::from(day.weekday().to_monday_zero_offset()))
}

pub fn next_month(first_of_month: Date) -> Result<Date> {
    first_of_month
        .checked_add(Span::new().months(1))
        .map_err(AnalyticsError::period)
}

pub fn whole_seconds(at: Timestamp) -> Timestamp {
    Timestamp::from_second(at.as_second()).unwrap_or(at)
}

#[cfg(test)]
mod tests;

//! Growth and the disk forecast, from the daily samples the disk watch keeps.

use std::collections::BTreeMap;

use jiff::tz::TimeZone;
use server_common::api::{DiskForecast, GrowthLine};

use crate::reports::store::SampleRow;

const GROWTH_SUBJECTS: [(&str, &str); 3] = [
    ("database", "size:database"),
    ("archive", "size:archive"),
    ("backups", "size:backups"),
];
const FORECAST_MIN_POINTS: usize = 3;
const FORECAST_MIN_SPAN_DAYS: i64 = 3;
const FORECAST_CAP_DAYS: f64 = 3650.0;

/// Days since 1970-01-01 of a `YYYY-MM-DD` UTC day.
pub(crate) fn day_number(day: &str) -> Option<i64> {
    let date: jiff::civil::Date = day.parse().ok()?;
    let at = date.to_zoned(TimeZone::UTC).ok()?;
    Some(at.timestamp().as_second().div_euclid(86_400))
}

fn series(samples: &[SampleRow], subject: &str) -> Vec<(i64, i64)> {
    let mut points: Vec<(i64, i64)> = samples
        .iter()
        .filter(|row| row.subject == subject)
        .filter_map(|row| Some((day_number(&row.day)?, row.bytes)))
        .collect();
    points.sort_by_key(|point| point.0);
    points
}

fn change_percent(current: i64, previous: Option<i64>) -> Option<f64> {
    let previous = previous.filter(|previous| *previous > 0)?;
    Some((current - previous) as f64 * 100.0 / previous as f64)
}

/// `messages_weeks` is the count of messages dated in each week, this week first.
pub(crate) fn growth(samples: &[SampleRow], messages_weeks: &[i64]) -> Vec<GrowthLine> {
    let mut lines = Vec::new();
    if let Some(current) = messages_weeks.first().copied() {
        let earlier = &messages_weeks[1..];
        let total: i64 = earlier.iter().sum();
        let previous = (!earlier.is_empty() && total > 0).then(|| total / earlier.len() as i64);
        lines.push(GrowthLine {
            subject: "messages_per_week".to_string(),
            current,
            previous,
            change_percent: change_percent(current, previous),
        });
    }
    for (name, subject) in GROWTH_SUBJECTS {
        let points = series(samples, subject);
        let Some(&(latest_day, current)) = points.last() else {
            continue;
        };
        let previous = points
            .iter()
            .rev()
            .find(|(day, _)| *day <= latest_day - 7)
            .map(|(_, bytes)| *bytes);
        lines.push(GrowthLine {
            subject: name.to_string(),
            current,
            previous,
            change_percent: change_percent(current, previous),
        });
    }
    lines
}

/// Bytes lost per day: the least-squares slope of the points, sign reversed. `None` with too
/// few points, or a span too short to say anything.
pub(crate) fn lost_per_day(points: &[(i64, i64)]) -> Option<f64> {
    if points.len() < FORECAST_MIN_POINTS {
        return None;
    }
    let first = points.first()?.0;
    let last = points.last()?.0;
    if last - first < FORECAST_MIN_SPAN_DAYS {
        return None;
    }
    let n = points.len() as f64;
    let (mut sx, mut sy, mut sxy, mut sxx) = (0.0, 0.0, 0.0, 0.0);
    for (day, bytes) in points {
        let x = (*day - first) as f64;
        let y = *bytes as f64;
        sx += x;
        sy += y;
        sxy += x * y;
        sxx += x * x;
    }
    let denominator = n * sxx - sx * sx;
    if denominator.abs() < f64::EPSILON {
        return None;
    }
    Some(-(n * sxy - sx * sy) / denominator)
}

pub(crate) fn forecasts(samples: &[SampleRow]) -> Vec<DiskForecast> {
    let mut volumes: BTreeMap<String, Vec<(i64, i64)>> = BTreeMap::new();
    for row in samples {
        let Some(volume) = row.subject.strip_prefix("free:") else {
            continue;
        };
        if let Some(day) = day_number(&row.day) {
            volumes
                .entry(volume.to_string())
                .or_default()
                .push((day, row.bytes));
        }
    }
    volumes
        .into_iter()
        .filter_map(|(volume, mut points)| {
            points.sort_by_key(|point| point.0);
            let free = points.last()?.1.max(0);
            let lost = lost_per_day(&points)?;
            let days_left = (lost > 0.0)
                .then(|| (free as f64 / lost).ceil().min(FORECAST_CAP_DAYS))
                .map(|days| days as u32);
            Some(DiskForecast {
                volume,
                free_bytes: u64::try_from(free).unwrap_or(0),
                lost_per_day: lost.round() as i64,
                days_left,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests;

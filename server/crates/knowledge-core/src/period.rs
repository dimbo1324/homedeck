//! Periods in words, in Russian, English or Spanish ("прошлая неделя", "last month",
//! "desde octubre"), resolved to exact bounds in the owner's zone (spec F-SR-3). The resolver
//! is homedeck-knowledge's; this is its server-facing shape, in `jiff` instants.

use homedeck_chats::UtcSeconds;
use homedeck_knowledge::period::{PeriodContext, resolve};
use jiff::Timestamp;
use jiff::tz::TimeZone;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Period {
    pub from: Timestamp,
    pub to: Timestamp,
    /// The period as a person reads it, e.g. "last week (Dec 8 – Dec 14)".
    pub label: String,
}

/// Resolves `text` at `now` in `zone`; `None` when the words are not a period.
pub fn resolve_period(text: &str, now: Timestamp, zone: &TimeZone) -> Option<Period> {
    let context = PeriodContext::new(UtcSeconds(now.as_second()), zone.clone());
    let resolved = resolve(text, &context)?;
    Some(Period {
        from: Timestamp::from_second(resolved.since.0).ok()?,
        to: Timestamp::from_second(resolved.until.0).ok()?,
        label: resolved.label,
    })
}

/// The last `days` days up to `now`: the default period of a digest and of `/hot week`.
pub fn last_days(days: i64, now: Timestamp) -> Period {
    let from = now
        .checked_sub(jiff::SignedDuration::from_hours(24 * days))
        .unwrap_or(now);
    Period {
        from,
        to: now,
        label: format!("last {days} days"),
    }
}

/// `day`, `week`, `month` as the bot's `/hot` takes them, else words for [`resolve_period`].
pub fn resolve_shorthand(text: &str, now: Timestamp, zone: &TimeZone) -> Option<Period> {
    match text.trim().to_ascii_lowercase().as_str() {
        "" | "week" | "неделя" | "semana" => Some(last_days(7, now)),
        "day" | "день" | "dia" | "día" => Some(last_days(1, now)),
        "month" | "месяц" | "mes" => Some(last_days(30, now)),
        other => resolve_period(other, now, zone),
    }
}

#[cfg(test)]
mod tests;

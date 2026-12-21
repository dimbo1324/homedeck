//! The Telegram session, read from the collector's last status: the control API cannot ask
//! Telegram itself, and the collector says `need_login` when the session was refused.

use jiff::{Span, Timestamp};

use super::decision::Verdict;
use crate::state::CachedStatus;

const STALE_AFTER_HOURS: i64 = 6;

pub(super) fn verdict(cached: Option<&CachedStatus>, now: Timestamp) -> Verdict {
    let Some(cached) = cached else {
        return Verdict::Unknown;
    };
    let fresh_until = cached
        .seen_at
        .checked_add(Span::new().hours(STALE_AFTER_HOURS))
        .unwrap_or(cached.seen_at);
    if now > fresh_until {
        return Verdict::Unknown;
    }
    match cached.status.run_state.as_str() {
        "need_login" => Verdict::Rejected,
        "not_configured" => Verdict::NotSet,
        "error" | "stopped" => Verdict::Unknown,
        _ => Verdict::Valid,
    }
}

#[cfg(test)]
mod tests;

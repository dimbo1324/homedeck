//! A delay that doubles after every failure, up to a ceiling.

use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Backoff {
    first: Duration,
    max: Duration,
}

impl Backoff {
    pub(crate) const fn new(first: Duration, max: Duration) -> Self {
        Self { first, max }
    }

    pub(crate) const fn first(self) -> Duration {
        self.first
    }

    /// The delay that follows `delay`.
    pub(crate) fn after(self, delay: Duration) -> Duration {
        (delay * 2).min(self.max)
    }
}

/// What a chat that cannot be read, or whose history keeps failing, waits between tries:
/// a minute, doubling, at most an hour.
pub(crate) const CHAT_RETRY: Backoff =
    Backoff::new(Duration::from_secs(60), Duration::from_secs(60 * 60));

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_delay_doubles_and_stops_at_the_ceiling() {
        let mut delay = CHAT_RETRY.first();
        let mut seen = vec![delay.as_secs()];
        for _ in 0..8 {
            delay = CHAT_RETRY.after(delay);
            seen.push(delay.as_secs());
        }
        assert_eq!(seen, [60, 120, 240, 480, 960, 1920, 3600, 3600, 3600]);
    }
}

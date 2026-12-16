//! Where "now" comes from. Sleeping is always `tokio::time::sleep`, which tests pause.

use std::sync::Arc;

use homedeck_chats::UtcSeconds;
pub use homedeck_chats::writer::Clock;

pub(crate) const SECONDS_PER_DAY: i64 = 86_400;
pub(crate) const SECONDS_PER_MINUTE: u64 = 60;

#[derive(Debug, Clone, Copy, Default)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> UtcSeconds {
        let seconds = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |elapsed| {
                i64::try_from(elapsed.as_secs()).unwrap_or(i64::MAX)
            });
        UtcSeconds(seconds)
    }
}

/// One clock for every task and every blocking closure.
#[derive(Clone)]
pub struct SharedClock(Arc<dyn Clock + Send + Sync>);

impl SharedClock {
    pub fn new(clock: impl Clock + Send + Sync + 'static) -> Self {
        Self(Arc::new(clock))
    }

    pub fn system() -> Self {
        Self::new(SystemClock)
    }
}

impl Clock for SharedClock {
    fn now(&self) -> UtcSeconds {
        self.0.now()
    }
}

impl std::fmt::Debug for SharedClock {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("SharedClock")
    }
}

/// A clock that follows tokio's (paused) time from a chosen start, for tests.
#[cfg(test)]
#[derive(Debug, Clone, Copy)]
pub(crate) struct VirtualClock {
    start_utc: i64,
    started: tokio::time::Instant,
}

#[cfg(test)]
impl VirtualClock {
    pub(crate) fn new(start_utc: i64) -> Self {
        Self {
            start_utc,
            started: tokio::time::Instant::now(),
        }
    }
}

#[cfg(test)]
impl Clock for VirtualClock {
    fn now(&self) -> UtcSeconds {
        let elapsed = tokio::time::Instant::now().duration_since(self.started);
        UtcSeconds(self.start_utc + i64::try_from(elapsed.as_secs()).unwrap_or(0))
    }
}

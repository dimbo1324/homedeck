//! The cached status and its publisher: `evt.collector.status` on every change (at most once
//! a second) and at least every ten seconds (spec F-COL-3).

use std::sync::{PoisonError, RwLock};
use std::time::{Duration, Instant};

use async_trait::async_trait;
use jiff::Timestamp;
use server_common::bus::Bus;
use server_common::health::ReadinessCheck;
use server_common::subjects;
use tokio::sync::Notify;
use tokio_util::sync::CancellationToken;

use server_common::ctl::CollectorStatus;

pub(crate) const REFRESH: Duration = Duration::from_secs(10);
const MIN_GAP: Duration = Duration::from_secs(1);
const TICK: Duration = Duration::from_secs(1);

pub(crate) mod run_state {
    pub(crate) const STARTING: &str = "starting";
    pub(crate) const STOPPED: &str = "stopped";
    pub(crate) const ERROR: &str = "error";
    pub(crate) const NOT_CONFIGURED: &str = "not_configured";
}

pub(crate) struct StatusCache {
    current: RwLock<CollectorStatus>,
    changed: Notify,
}

pub(crate) fn blank(state: &str, warnings: Vec<String>) -> CollectorStatus {
    CollectorStatus {
        at: Timestamp::now(),
        run_state: state.to_string(),
        chats: Vec::new(),
        disk: None,
        flood_waits: Vec::new(),
        warnings,
        library: Vec::new(),
        library_synced: false,
    }
}

impl StatusCache {
    pub(crate) fn new() -> Self {
        Self {
            current: RwLock::new(blank(run_state::STARTING, Vec::new())),
            changed: Notify::new(),
        }
    }

    pub(crate) fn set(&self, status: CollectorStatus) {
        *self.current.write().unwrap_or_else(PoisonError::into_inner) = status;
        self.changed.notify_one();
    }

    /// The cached status, stamped with the moment it is read.
    pub(crate) fn snapshot(&self) -> CollectorStatus {
        let mut status = self
            .current
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        status.at = Timestamp::now();
        status
    }

    pub(crate) fn run_state(&self) -> String {
        self.current
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .run_state
            .clone()
    }
}

fn fingerprint(status: &CollectorStatus) -> Option<String> {
    let mut stripped = status.clone();
    stripped.at = Timestamp::UNIX_EPOCH;
    serde_json::to_string(&stripped).ok()
}

async fn publish(bus: &Bus, status: &CollectorStatus) {
    if let Err(error) = bus.publish_core(subjects::COLLECTOR_STATUS, status).await {
        tracing::warn!(%error, "could not publish the collector status");
    }
}

/// Publishes until `cancel` fires. The final "stopped" status is the caller's to send once
/// the facade has stopped, through [`publish_final`].
pub(crate) async fn run_publisher(
    bus: Bus,
    cache: std::sync::Arc<StatusCache>,
    cancel: CancellationToken,
) {
    let mut last: Option<(Option<String>, Instant)> = None;
    loop {
        let due = match &last {
            None => true,
            Some((print, at)) => {
                let elapsed = at.elapsed();
                elapsed >= REFRESH
                    || (elapsed >= MIN_GAP && *print != fingerprint(&cache.snapshot()))
            }
        };
        if due {
            let snapshot = cache.snapshot();
            publish(&bus, &snapshot).await;
            last = Some((fingerprint(&snapshot), Instant::now()));
        }
        tokio::select! {
            () = cancel.cancelled() => return,
            () = cache.changed.notified() => {}
            () = tokio::time::sleep(TICK) => {}
        }
    }
}

pub(crate) async fn publish_final(bus: &Bus, cache: &StatusCache) {
    cache.set(blank(run_state::STOPPED, Vec::new()));
    publish(bus, &cache.snapshot()).await;
    if let Err(error) = bus.client().flush().await {
        tracing::debug!(%error, "flush after the final status failed");
    }
}

/// `/readyz`: the collector is ready unless it is in the `error` state. Waiting for a login
/// or for credentials is a healthy state: the login commands must reach the container.
pub(crate) struct CollectorReady(pub(crate) std::sync::Arc<StatusCache>);

#[async_trait]
impl ReadinessCheck for CollectorReady {
    fn name(&self) -> &'static str {
        "collector"
    }

    async fn check(&self) -> Result<(), String> {
        let state = self.0.run_state();
        if state == run_state::ERROR {
            Err(state)
        } else {
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests;

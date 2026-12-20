//! Every service says it is alive every 30 s (spec F-SCH-2). The gaps between heartbeats are
//! how the control API tells a sleep, a hibernation or a power-off from a quiet night.

use std::time::Duration;

use async_trait::async_trait;
use tokio_util::sync::CancellationToken;

use crate::error::Result;

pub const INTERVAL: Duration = Duration::from_secs(30);
/// A gap longer than this between two heartbeats means the machine was not running (F-SCH-4).
pub const SLEEP_GAP: Duration = Duration::from_secs(120);
/// A service silent for longer than this is reported as down (spec §6.12).
pub const DOWN_AFTER: Duration = Duration::from_secs(180);

#[async_trait]
pub trait HeartbeatSink: Send + Sync {
    async fn beat(&self, service: &str) -> Result<()>;
}

/// Beats until `cancel` fires. A failed beat is logged and retried on the next tick: a
/// database restart must not take the service down with it.
pub async fn run(sink: &dyn HeartbeatSink, service: &str, cancel: CancellationToken) {
    let mut ticker = tokio::time::interval(INTERVAL);
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        tokio::select! {
            () = cancel.cancelled() => return,
            _ = ticker.tick() => {
                if let Err(error) = sink.beat(service).await {
                    tracing::warn!(%error, "heartbeat failed");
                }
            }
        }
    }
}

/// A heartbeat sent over the bus, for a service without a database.
pub struct BusHeartbeat {
    pub bus: crate::bus::Bus,
    pub version: String,
}

#[async_trait]
impl HeartbeatSink for BusHeartbeat {
    async fn beat(&self, service: &str) -> Result<()> {
        let beat = crate::events::Heartbeat {
            service: service.to_string(),
            at: jiff::Timestamp::now(),
            version: self.version.clone(),
        };
        self.bus
            .publish_core(&crate::subjects::heartbeat(service), &beat)
            .await
    }
}

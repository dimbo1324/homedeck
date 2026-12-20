//! What the collector says: status snapshots go to the cache, notifications to alerts, and
//! every event to the log. Only ids, counters and short words travel in these events, which
//! is what lets them be logged.

use std::sync::Arc;

use homedeck_telegram::{Level, ServiceEvent};
use tokio::sync::mpsc::UnboundedReceiver;
use tokio_util::sync::CancellationToken;

use crate::alerts::{Alerts, StatusWatch, classify};
use crate::convert::status_from;
use crate::status::StatusCache;

fn log(event: &ServiceEvent) {
    match event {
        ServiceEvent::Log {
            level,
            component,
            chat_id,
            message,
        } => match level {
            Level::Info => tracing::info!(component, chat_id, detail = %message, "collector"),
            Level::Warning => tracing::warn!(component, chat_id, detail = %message, "collector"),
            _ => tracing::error!(component, chat_id, detail = %message, "collector"),
        },
        ServiceEvent::Notification {
            level,
            chat_id,
            title,
            message,
        } => match level {
            Level::Info => tracing::info!(title, chat_id, detail = %message, "collector notice"),
            Level::Warning => {
                tracing::warn!(title, chat_id, detail = %message, "collector notice");
            }
            _ => tracing::error!(title, chat_id, detail = %message, "collector notice"),
        },
        ServiceEvent::Login { step, problem } => {
            tracing::info!(step = step.as_str(), problem, "sign-in step");
        }
        _ => {}
    }
}

async fn handle(
    event: ServiceEvent,
    cache: &StatusCache,
    alerts: &Alerts,
    watch: &mut StatusWatch,
) {
    if let ServiceEvent::Status(status) = &event {
        let candidates = watch.observe(status);
        cache.set(status_from(status));
        for candidate in candidates {
            alerts.raise(candidate).await;
        }
        return;
    }
    log(&event);
    if let Some(candidate) = classify(&event) {
        alerts.raise(candidate).await;
    }
}

/// Handles events until `stop` fires and the queue is empty. `stop` is cancelled only after
/// the facade has stopped, so the last notifications of a shutdown are still handled.
pub(crate) async fn run(
    mut events: UnboundedReceiver<ServiceEvent>,
    cache: Arc<StatusCache>,
    alerts: Arc<Alerts>,
    stop: CancellationToken,
) {
    let mut watch = StatusWatch::default();
    loop {
        tokio::select! {
            biased;
            next = events.recv() => match next {
                Some(event) => handle(event, &cache, &alerts, &mut watch).await,
                None => return,
            },
            () = stop.cancelled() => {
                while let Ok(event) = events.try_recv() {
                    handle(event, &cache, &alerts, &mut watch).await;
                }
                return;
            }
        }
    }
}

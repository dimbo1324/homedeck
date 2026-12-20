//! Heartbeats of services without a database, and the service-down monitor.

use std::time::Duration;

use futures::StreamExt;
use jiff::Timestamp;
use serde_json::json;
use server_common::events::{AlertLevel, Heartbeat};
use server_common::heartbeat::DOWN_AFTER;
use server_common::subjects;
use server_db::heartbeat;

use crate::state::{AppState, SERVICE};

const CHECK_EVERY: Duration = Duration::from_secs(60);

/// The services the stack is expected to run; one that never sent a heartbeat is `unknown`.
pub(crate) const EXPECTED_SERVICES: [&str; 10] = [
    "collector",
    "indexer",
    "control-api",
    "agent",
    "analytics",
    "transcriber",
    "enricher",
    "vision",
    "linker",
    "bot",
];

/// Records `evt.heartbeat.*`: the linker is on the sandbox network and has no database.
pub(crate) async fn run_relay(state: AppState) {
    let mut subscription = match state.bus.client().subscribe(subjects::HEARTBEAT_ALL).await {
        Ok(subscription) => subscription,
        Err(error) => {
            tracing::error!(%error, "could not subscribe to heartbeats");
            return;
        }
    };
    loop {
        let message = tokio::select! {
            () = state.cancel.cancelled() => return,
            message = subscription.next() => message,
        };
        let Some(message) = message else {
            tracing::warn!("the heartbeat subscription ended");
            return;
        };
        let Ok(beat) = serde_json::from_slice::<Heartbeat>(&message.payload) else {
            tracing::warn!("a heartbeat could not be decoded");
            continue;
        };
        let expected = subjects::heartbeat(&beat.service);
        if message.subject.as_str() != expected || !valid_service(&beat.service) {
            tracing::warn!("a heartbeat named a service other than its subject");
            continue;
        }
        if let Err(error) =
            heartbeat::record(&state.pool, &beat.service, Timestamp::now(), &beat.version).await
        {
            tracing::warn!(service = %beat.service, %error, "could not record a heartbeat");
        }
    }
}

fn valid_service(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
}

/// Raises one `service_down` warning when a service has been silent for [`DOWN_AFTER`], and
/// one `service_up` notice when it returns. Quiet while the system is waking up.
pub(crate) async fn run_service_monitor(state: AppState) {
    let mut ticker = tokio::time::interval(CHECK_EVERY);
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        tokio::select! {
            () = state.cancel.cancelled() => return,
            _ = ticker.tick() => {}
        }
        check(&state).await;
    }
}

pub(crate) async fn check(state: &AppState) {
    let beats = match heartbeat::all(&state.pool).await {
        Ok(beats) => beats,
        Err(error) => {
            tracing::warn!(%error, "could not read the heartbeats");
            return;
        }
    };
    let now = Timestamp::now();
    let quiet = state.is_quiet();
    let mut alerted = state.down_alerted.lock().await;
    for beat in beats {
        if beat.service == SERVICE {
            continue;
        }
        let silent_s = (now.as_second() - beat.at.as_second()).max(0);
        let down = u64::try_from(silent_s).is_ok_and(|silent| silent > DOWN_AFTER.as_secs());
        let was_down = alerted.get(&beat.service).copied().unwrap_or(false);
        if down && !was_down {
            if quiet {
                continue;
            }
            alerted.insert(beat.service.clone(), true);
            let minutes = silent_s / 60;
            raise(
                state,
                AlertLevel::Warning,
                "service_down",
                format!("Сервис {} не отвечает уже {} мин.", beat.service, minutes),
                &beat.service,
            )
            .await;
        } else if !down && was_down {
            alerted.insert(beat.service.clone(), false);
            raise(
                state,
                AlertLevel::Info,
                "service_up",
                format!("Сервис {} снова отвечает.", beat.service),
                &beat.service,
            )
            .await;
        }
    }
}

async fn raise(state: &AppState, level: AlertLevel, code: &str, message: String, service: &str) {
    if let Err(error) = state
        .bus
        .alert(level, code, message, json!({ "service": service }))
        .await
    {
        tracing::warn!(%error, code, "could not raise an alert");
    }
}

#[cfg(test)]
mod tests;

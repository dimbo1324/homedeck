//! Talking to the collector: request-reply commands, and the cache of its status.
//!
//! Nothing here logs a request: a login request carries a phone number, a code or a password.

use std::time::Duration;

use futures::StreamExt;
use jiff::Timestamp;
use redis::AsyncCommands;
use server_common::CommonError;
use server_common::cache_keys;
use server_common::ctl::{CollectorReply, CollectorRequest, CollectorStatus, commands};
use server_common::events::Envelope;
use server_common::subjects;

use crate::auth::Caller;
use crate::failure::ApiFailure;
use crate::state::{AppState, CachedStatus};

const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);

pub(crate) fn request_for(caller: &Caller) -> CollectorRequest {
    CollectorRequest {
        actor: caller.actor.clone(),
        ..CollectorRequest::default()
    }
}

pub(crate) async fn call(
    state: &AppState,
    command: &str,
    request: CollectorRequest,
) -> Result<CollectorReply, ApiFailure> {
    let subject = subjects::ctl_collector(command);
    match state
        .bus
        .request::<CollectorRequest, CollectorReply>(&subject, &request, REQUEST_TIMEOUT)
        .await
    {
        Ok(CollectorReply::Error { code, message }) => Err(refusal(&code, &message)),
        Ok(reply) => Ok(reply),
        Err(CommonError::Request { .. }) => Err(ApiFailure::collector_unavailable()),
        Err(CommonError::Codec(_)) => Err(ApiFailure::upstream(
            "the collector's reply could not be read",
        )),
        Err(other) => Err(other.into()),
    }
}

fn refusal(code: &str, message: &str) -> ApiFailure {
    match code {
        "not_found" => ApiFailure::not_found(message),
        "bad_request" | "invalid" => ApiFailure::bad_request(message),
        _ => ApiFailure::conflict(format!("{code}: {message}")),
    }
}

/// Tells the collector to re-read `chats.toml`. The collector also watches the file, so a
/// failure here only delays the pick-up.
pub(crate) async fn reload_library(state: &AppState, caller: &Caller) {
    if let Err(failure) = call(state, commands::RELOAD_LIBRARY, request_for(caller)).await {
        tracing::info!(reason = %failure, "the collector was not told to reload the library");
    }
}

/// The newest status: from memory, else from Valkey (after a restart of this service).
pub(crate) async fn snapshot(state: &AppState) -> Option<CachedStatus> {
    if let Some(cached) = state.collector.read().await.clone() {
        return Some(cached);
    }
    let mut connection = state.valkey.clone()?;
    let raw: redis::RedisResult<Option<String>> =
        connection.get(cache_keys::COLLECTOR_STATUS).await;
    match raw {
        Ok(Some(text)) => serde_json::from_str(&text).ok(),
        Ok(None) => None,
        Err(error) => {
            tracing::warn!(%error, "could not read the cached collector status");
            None
        }
    }
}

/// Keeps the cache fresh from `evt.collector.status` and feeds the library sync.
pub(crate) async fn run_status_listener(state: AppState) {
    let mut subscription = match state
        .bus
        .client()
        .subscribe(subjects::COLLECTOR_STATUS)
        .await
    {
        Ok(subscription) => subscription,
        Err(error) => {
            tracing::error!(%error, "could not subscribe to the collector status");
            return;
        }
    };
    loop {
        let message = tokio::select! {
            () = state.cancel.cancelled() => return,
            message = subscription.next() => message,
        };
        let Some(message) = message else {
            tracing::warn!("the collector status subscription ended");
            return;
        };
        let Some(status) = decode(&message.payload) else {
            tracing::warn!("a collector status could not be decoded");
            continue;
        };
        store(&state, status).await;
    }
}

fn decode(payload: &[u8]) -> Option<CollectorStatus> {
    serde_json::from_slice::<CollectorStatus>(payload)
        .ok()
        .or_else(|| {
            Envelope::<CollectorStatus>::decode(payload)
                .ok()
                .map(|envelope| envelope.payload)
        })
}

async fn store(state: &AppState, status: CollectorStatus) {
    let cached = CachedStatus {
        status,
        seen_at: Timestamp::now(),
    };
    *state.collector.write().await = Some(cached.clone());
    if let Some(mut connection) = state.valkey.clone()
        && let Ok(text) = serde_json::to_string(&cached)
    {
        let saved: redis::RedisResult<()> = connection
            .set_ex(
                cache_keys::COLLECTOR_STATUS,
                text,
                cache_keys::COLLECTOR_STATUS_TTL.as_secs(),
            )
            .await;
        if let Err(error) = saved {
            tracing::warn!(%error, "could not cache the collector status");
        }
    }
    crate::library_sync::on_status(state, &cached.status).await;
}

#[cfg(test)]
mod tests;

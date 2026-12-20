//! The GPU lock (spec F-TR-6): one heavy model on the 4 GB card at a time.
//!
//! An entry `gpu` in the KV bucket `locks`. Taking it is a `create`, which fails when the
//! key exists; holding it is renewing the entry before the bucket's age limit
//! ([`subjects::LOCK_TTL`]) expires it; releasing it is a delete. A holder that dies stops
//! renewing and the entry ages out, so a crash never wedges the GPU for longer than the TTL.
//! The transcriber, vision's picture descriptions and a local model call all take it.

use std::time::Duration;

use async_nats::jetstream::kv;
use bytes::Bytes;
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;

use crate::bus::Bus;
use crate::error::{CommonError, Result};
use crate::subjects;

const RENEW_EVERY: Duration = Duration::from_secs(60);
const POLL_EVERY: Duration = Duration::from_secs(5);

/// A held lock. Dropping it without [`GpuGuard::release`] stops the renewal; the entry then
/// ages out on its own.
pub struct GpuGuard {
    store: kv::Store,
    stop: CancellationToken,
    renewer: Option<JoinHandle<()>>,
    holder: String,
}

impl GpuGuard {
    pub async fn release(mut self) {
        self.stop.cancel();
        if let Some(renewer) = self.renewer.take() {
            let _ = renewer.await;
        }
        if let Err(error) = self.store.delete(subjects::GPU_LOCK_KEY).await {
            tracing::warn!(holder = %self.holder, %error, "could not release the GPU lock; it will age out");
        } else {
            tracing::debug!(holder = %self.holder, "GPU lock released");
        }
    }
}

impl Drop for GpuGuard {
    fn drop(&mut self) {
        self.stop.cancel();
    }
}

/// Takes the lock once, or reports who holds it.
pub async fn try_acquire(bus: &Bus, holder: &str) -> Result<GpuGuard> {
    let store = bus
        .jetstream()
        .get_key_value(subjects::LOCKS_BUCKET)
        .await
        .map_err(CommonError::bus)?;
    let value = Bytes::from(holder.to_string());
    let revision = match store.create(subjects::GPU_LOCK_KEY, value.clone()).await {
        Ok(revision) => revision,
        Err(_) => {
            let current = store
                .get(subjects::GPU_LOCK_KEY)
                .await
                .ok()
                .flatten()
                .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
                .unwrap_or_else(|| "unknown".to_string());
            return Err(CommonError::GpuBusy { holder: current });
        }
    };
    let stop = CancellationToken::new();
    let renewer = tokio::spawn(renew(store.clone(), value, revision, stop.clone(), holder.to_string()));
    tracing::debug!(holder, "GPU lock taken");
    Ok(GpuGuard {
        store,
        stop,
        renewer: Some(renewer),
        holder: holder.to_string(),
    })
}

/// Waits for the lock until `cancel` fires.
pub async fn acquire(bus: &Bus, holder: &str, cancel: &CancellationToken) -> Result<GpuGuard> {
    loop {
        match try_acquire(bus, holder).await {
            Ok(guard) => return Ok(guard),
            Err(CommonError::GpuBusy { .. }) => {}
            Err(other) => return Err(other),
        }
        tokio::select! {
            () = cancel.cancelled() => return Err(CommonError::Bus("cancelled while waiting for the GPU".to_string())),
            () = tokio::time::sleep(POLL_EVERY) => {}
        }
    }
}

async fn renew(store: kv::Store, value: Bytes, mut revision: u64, stop: CancellationToken, holder: String) {
    loop {
        tokio::select! {
            () = stop.cancelled() => return,
            () = tokio::time::sleep(RENEW_EVERY) => {}
        }
        match store.update(subjects::GPU_LOCK_KEY, value.clone(), revision).await {
            Ok(next) => revision = next,
            Err(error) => {
                tracing::error!(%holder, %error, "lost the GPU lock while holding it");
                return;
            }
        }
    }
}

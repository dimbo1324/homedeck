//! The GPU lock (spec F-TR-6): one heavy model on the 4 GB card at a time.
//!
//! An entry `gpu` in the KV bucket `locks`. Taking it is a `create`, which fails when the
//! key exists; holding it is renewing the entry before the bucket's age limit
//! ([`subjects::LOCK_TTL`]) expires it; releasing it is a delete. A holder that dies stops
//! renewing and the entry ages out, so a crash never wedges the GPU for longer than the TTL.
//! The transcriber, vision's picture descriptions and a local model call all take it.

use std::time::{Duration, Instant};

use async_nats::jetstream::kv;
use bytes::Bytes;
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;

use crate::bus::Bus;
use crate::error::{CommonError, Result};
use crate::logging::{note, observe};
use crate::subjects;

const RENEW_EVERY: Duration = Duration::from_secs(60);
const POLL_EVERY: Duration = Duration::from_secs(5);

/// A held lock. Dropping it without [`GpuGuard::release`] stops the renewal; the entry then
/// ages out on its own.
pub struct GpuGuard {
    store: kv::Store,
    stop: CancellationToken,
    /// Ends with the revision of the entry this holder wrote last, or `None` once it lost it.
    renewer: Option<JoinHandle<Option<u64>>>,
    holder: String,
    taken: Instant,
}

impl GpuGuard {
    pub async fn release(mut self) {
        self.stop.cancel();
        let revision = match self.renewer.take() {
            Some(renewer) => renewer.await.ok().flatten(),
            None => None,
        };
        let held_ms = u64::try_from(self.taken.elapsed().as_millis()).unwrap_or(u64::MAX);
        // A holder that slept past the age limit no longer owns the entry: whoever holds it
        // now keeps it, so only the revision this holder wrote may be deleted.
        let Some(revision) = revision else {
            tracing::warn!(holder = %self.holder, held_ms, "the GPU lock was lost before its release");
            return;
        };
        let deleted = self
            .store
            .delete_expect_revision(subjects::GPU_LOCK_KEY, Some(revision))
            .await;
        match deleted {
            Ok(()) => tracing::debug!(holder = %self.holder, held_ms, "GPU lock released"),
            Err(error) => {
                tracing::warn!(holder = %self.holder, held_ms, %error, "could not release the GPU lock; it will age out");
            }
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
    let renewer = tokio::spawn(renew(
        store.clone(),
        value,
        revision,
        stop.clone(),
        holder.to_string(),
    ));
    tracing::debug!(holder, "GPU lock taken");
    Ok(GpuGuard {
        store,
        stop,
        renewer: Some(renewer),
        holder: holder.to_string(),
        taken: Instant::now(),
    })
}

/// Waits for the lock until `cancel` fires.
pub async fn acquire(bus: &Bus, holder: &str, cancel: &CancellationToken) -> Result<GpuGuard> {
    let span = crate::process!("gpu.wait", holder);
    observe(span, wait(bus, holder, cancel)).await
}

async fn wait(bus: &Bus, holder: &str, cancel: &CancellationToken) -> Result<GpuGuard> {
    loop {
        match try_acquire(bus, holder).await {
            Ok(guard) => return Ok(guard),
            Err(CommonError::GpuBusy { holder: busy }) => note("waited_for", busy),
            Err(other) => return Err(other),
        }
        tokio::select! {
            () = cancel.cancelled() => return Err(CommonError::Bus("cancelled while waiting for the GPU".to_string())),
            () = tokio::time::sleep(POLL_EVERY) => {}
        }
    }
}

async fn renew(
    store: kv::Store,
    value: Bytes,
    mut revision: u64,
    stop: CancellationToken,
    holder: String,
) -> Option<u64> {
    loop {
        tokio::select! {
            () = stop.cancelled() => return Some(revision),
            () = tokio::time::sleep(RENEW_EVERY) => {}
        }
        match store
            .update(subjects::GPU_LOCK_KEY, value.clone(), revision)
            .await
        {
            Ok(next) => revision = next,
            Err(error) => {
                tracing::error!(%holder, %error, "lost the GPU lock while holding it");
                return None;
            }
        }
    }
}

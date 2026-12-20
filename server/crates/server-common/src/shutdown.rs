//! Graceful stop (spec §9.2.7): on SIGTERM or Ctrl-C every service finishes the work in
//! hand within [`GRACE`] and exits. Docker's `stop_grace_period` is set above it.

use std::time::Duration;

use tokio_util::sync::CancellationToken;

pub const GRACE: Duration = Duration::from_secs(20);

/// A token cancelled by the first SIGTERM or Ctrl-C.
pub fn signal_token() -> CancellationToken {
    let token = CancellationToken::new();
    let trigger = token.clone();
    tokio::spawn(async move {
        wait_for_signal().await;
        tracing::info!("shutdown requested");
        trigger.cancel();
    });
    token
}

#[cfg(unix)]
async fn wait_for_signal() {
    use tokio::signal::unix::{SignalKind, signal};
    match signal(SignalKind::terminate()) {
        Ok(mut terminate) => {
            tokio::select! {
                _ = terminate.recv() => {}
                _ = tokio::signal::ctrl_c() => {}
            }
        }
        Err(error) => {
            tracing::warn!(%error, "no SIGTERM handler; Ctrl-C only");
            let _ = tokio::signal::ctrl_c().await;
        }
    }
}

#[cfg(not(unix))]
async fn wait_for_signal() {
    let _ = tokio::signal::ctrl_c().await;
}

/// Waits for `task` at most [`GRACE`] after cancellation; a task still running is abandoned.
pub async fn join_within_grace<T>(task: tokio::task::JoinHandle<T>, name: &str) {
    match tokio::time::timeout(GRACE, task).await {
        Ok(Ok(_)) => {}
        Ok(Err(error)) => tracing::error!(task = name, %error, "task ended abnormally"),
        Err(_) => tracing::warn!(task = name, "task did not stop within the grace period"),
    }
}

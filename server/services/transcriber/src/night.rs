//! The night queue (spec F-TR-4, §6.14): recordings deferred during the day are taken oldest
//! first inside the owner's night window, and none is started after the window ends.

use std::sync::Arc;
use std::time::Duration;

use tokio_util::sync::CancellationToken;

use crate::store;
use crate::worker::{JobError, Worker};

const CHECK_EVERY: Duration = Duration::from_secs(60);
/// Night jobs treat an engine failure as final: nobody is waiting for a redelivery.
const FINAL_ATTEMPT: i64 = i64::MAX;

/// Takes deferred recordings one by one while the window is open and any are left. Returns
/// the number processed.
pub(crate) async fn drain(worker: &Arc<Worker>, cancel: &CancellationToken) -> usize {
    let mut processed = 0;
    while !cancel.is_cancelled() && worker.in_night_window(&worker.server_config()) {
        let job = match store::next_deferred(&worker.pool).await {
            Ok(Some(job)) => job,
            Ok(None) => break,
            Err(error) => {
                tracing::warn!(%error, "could not read the night queue");
                break;
            }
        };
        match worker.run_job(&job, FINAL_ATTEMPT, true).await {
            Ok(_) | Err(JobError::Fatal(_)) => processed += 1,
            Err(JobError::Retry(reason)) => {
                tracing::warn!(chat_id = job.chat_id, msg_id = job.msg_id, %reason, "a night job could not run; will try again");
                break;
            }
        }
    }
    processed
}

pub(crate) async fn run(worker: Arc<Worker>, cancel: CancellationToken) {
    loop {
        tokio::select! {
            () = cancel.cancelled() => return,
            () = tokio::time::sleep(CHECK_EVERY) => {}
        }
        drain(&worker, &cancel).await;
    }
}

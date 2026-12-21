//! The night queue (spec F-TR-4, §6.14): recordings deferred during the day are taken oldest
//! first inside the owner's night window, and none is started after the window ends.

use std::sync::Arc;
use std::time::Duration;

use server_common::logging::{note, observe, skipped, trace_id};
use server_common::process;
use tokio_util::sync::CancellationToken;

use crate::store;
use crate::worker::{JobError, Worker};

const CHECK_EVERY: Duration = Duration::from_secs(60);
/// Night jobs treat an engine failure as final: nobody is waiting for a redelivery.
pub(crate) const FINAL_ATTEMPT: i64 = i64::MAX;

/// Takes deferred recordings one by one while the window is open and any are left. Returns
/// the number processed.
pub(crate) async fn drain(worker: &Arc<Worker>, cancel: &CancellationToken) -> usize {
    let waiting = worker.in_night_window(&worker.server_config())
        && store::next_deferred(&worker.pool)
            .await
            .is_ok_and(|job| job.is_some());
    let span = if waiting {
        process!("transcriber.night_drain")
    } else {
        process!(debug, "transcriber.night_drain")
    };
    let drained = observe(span, async {
        let processed = take_deferred(worker, cancel).await;
        note("jobs", processed);
        if processed == 0 {
            skipped();
        }
        Ok::<_, std::convert::Infallible>(processed)
    })
    .await;
    drained.unwrap_or_default()
}

async fn take_deferred(worker: &Arc<Worker>, cancel: &CancellationToken) -> usize {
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
        trace_id::scope(trace_id::current_or_new(), drain(&worker, &cancel)).await;
    }
}

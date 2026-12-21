//! Recordings whose file is in a storage part that is not online (docs/storage-parts.md,
//! "Names that leave the disk"). They stay `deferred` with the reason `part_offline` and are
//! taken up again here as soon as their part is back, never failed and never dropped.

use std::sync::Arc;
use std::time::Duration;

use server_common::events::MediaJob;
use server_common::logging::{note, observe, skipped, trace_id};
use server_common::process;
use server_common::storage::{Storage, parse_media_path};
use tokio_util::sync::CancellationToken;

use crate::night::FINAL_ATTEMPT;
use crate::store;
use crate::worker::{JobError, Worker};

const CHECK_EVERY: Duration = Duration::from_secs(60);
const LOOK_AT: i64 = 200;

/// Whether the part a recording's file is in is online now. A path that names no part, or a
/// part the registry does not know, counts as ready, so that the job is run and failed for
/// what it is instead of waiting for ever.
fn part_is_back(storage: &Storage, job: &MediaJob) -> bool {
    match parse_media_path(&job.file_path) {
        Ok((number, _)) => storage.registry().part(number).is_none() || storage.is_online(number),
        Err(_) => true,
    }
}

/// The numbers of the registry's parts that are not online. Their rows are not even selected.
fn offline_parts(storage: &Storage) -> Vec<i32> {
    storage
        .offline_parts()
        .into_iter()
        .filter_map(|number| i32::try_from(number).ok())
        .collect()
}

/// Runs the waiting recordings whose part is back, oldest first, and returns how many ended.
/// Daytime rules apply as for any job: a long recording goes on to wait for the night.
pub(crate) async fn resume(worker: &Arc<Worker>, cancel: &CancellationToken) -> usize {
    let storage = match worker.storage() {
        Ok(storage) => storage,
        Err(error) => {
            tracing::warn!(%error, "the storage registry cannot be read; the waiting recordings stay");
            return 0;
        }
    };
    let waiting =
        match store::waiting_for_part(&worker.pool, LOOK_AT, &offline_parts(&storage)).await {
            Ok(jobs) => jobs,
            Err(error) => {
                tracing::warn!(%error, "could not read the recordings waiting for a part");
                return 0;
            }
        };
    if waiting.is_empty() {
        return 0;
    }
    let ready: Vec<MediaJob> = waiting
        .into_iter()
        .filter(|job| part_is_back(&storage, job))
        .collect();
    let span = if ready.is_empty() {
        process!(debug, "transcriber.part_resume")
    } else {
        process!("transcriber.part_resume")
    };
    let ended = observe(span, async {
        let mut ended = 0_usize;
        for job in &ready {
            if cancel.is_cancelled() {
                break;
            }
            match worker.run_job(job, FINAL_ATTEMPT, false).await {
                Ok(_) | Err(JobError::Fatal(_)) => ended += 1,
                Err(JobError::Retry(reason)) => {
                    tracing::warn!(chat_id = job.chat_id, msg_id = job.msg_id, %reason, "a waiting recording could not run; will try again");
                    break;
                }
            }
        }
        note("ready", ready.len());
        note("jobs", ended);
        if ended == 0 {
            skipped();
        }
        Ok::<_, std::convert::Infallible>(ended)
    })
    .await;
    ended.unwrap_or_default()
}

pub(crate) async fn run(worker: Arc<Worker>, cancel: CancellationToken) {
    loop {
        tokio::select! {
            () = cancel.cancelled() => return,
            () = tokio::time::sleep(CHECK_EVERY) => {}
        }
        trace_id::scope(trace_id::current_or_new(), resume(&worker, &cancel)).await;
    }
}

#[cfg(test)]
mod tests;

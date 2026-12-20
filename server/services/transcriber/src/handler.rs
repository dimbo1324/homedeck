//! The `transcriber` consumer on the MEDIA stream.

use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use server_common::bus::{Delivery, Handler, HandlerError, HandlerResult};
use server_common::events::MediaJob;

use crate::worker::{Done, JobError, Worker};

const KEEP_ALIVE: Duration = Duration::from_secs(60);

pub(crate) struct MediaHandler {
    worker: Arc<Worker>,
}

impl MediaHandler {
    pub(crate) fn new(worker: Arc<Worker>) -> Self {
        Self { worker }
    }
}

#[async_trait]
impl Handler for MediaHandler {
    async fn handle(&self, delivery: &Delivery) -> HandlerResult {
        let job: MediaJob = delivery.envelope::<MediaJob>()?.payload;
        let work = self.worker.run_job(&job, delivery.attempt, false);
        tokio::pin!(work);
        let mut ticker = tokio::time::interval(KEEP_ALIVE);
        ticker.tick().await;
        let outcome = loop {
            tokio::select! {
                result = &mut work => break result,
                _ = ticker.tick() => delivery.in_progress().await,
            }
        };
        match outcome {
            Ok(Done::Deferred) => {
                tracing::info!(chat_id = job.chat_id, msg_id = job.msg_id, "recording deferred to the night window");
                Ok(())
            }
            Ok(_) => Ok(()),
            Err(JobError::Retry(reason)) => Err(HandlerError::Retry(reason)),
            Err(JobError::Fatal(reason)) => Err(HandlerError::Fatal(reason)),
        }
    }
}

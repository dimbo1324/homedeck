//! The JOBS consumer: `job.digest.build` and `job.digest.rewrite` (durable `agent-jobs`).
//! The work is `server-digest`'s; this is the delivery rules around it.
//!
//! The event id of a finished job is recorded in `event_dedup`, and a redelivery of it is dropped.
//! A crash between the work and the record delivers the job again: a build then finds its own row
//! by the event id (`digests.job_id`) and never writes a second draft. Recording first would
//! instead lose a scheduled digest.

use std::future::Future;
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use server_common::bus::{ConsumerSpec, Delivery, Handler, HandlerError, HandlerResult};
use server_common::events::{DigestBuildJob, DigestRewriteJob, Envelope};
use server_common::logging::{note, observe, skipped};
use server_common::process;
use server_common::subjects::{self, consumers};
use server_db::PgPool;
use server_digest::{DigestDeps, DigestError};

const ACK_WAIT: Duration = Duration::from_secs(15 * 60);
const KEEPALIVE: Duration = Duration::from_secs(60);

pub(crate) fn spec() -> ConsumerSpec {
    ConsumerSpec::new(
        subjects::STREAM_JOBS.name,
        consumers::AGENT_JOBS,
        &[subjects::JOB_DIGEST_BUILD, subjects::JOB_DIGEST_REWRITE],
    )
    .ack_wait(ACK_WAIT)
}

pub(crate) struct DigestJobs {
    deps: Arc<DigestDeps>,
    pool: PgPool,
}

impl DigestJobs {
    pub(crate) fn new(deps: Arc<DigestDeps>) -> Self {
        let pool = deps.pool.clone();
        Self { deps, pool }
    }

    async fn already_done(&self, event_id: &str) -> Result<bool, HandlerError> {
        let found: Option<(i32,)> =
            sqlx::query_as("SELECT 1 FROM event_dedup WHERE consumer = $1 AND event_id = $2")
                .bind(consumers::AGENT_JOBS)
                .bind(event_id)
                .fetch_optional(&self.pool)
                .await
                .map_err(HandlerError::retry)?;
        Ok(found.is_some())
    }

    async fn mark_done(&self, event_id: &str) {
        if let Err(error) =
            server_db::dedup::first_time(&self.pool, consumers::AGENT_JOBS, event_id).await
        {
            tracing::warn!(%error, event_id, "could not record a finished job");
        }
    }
}

fn classify(error: DigestError) -> HandlerError {
    if error.is_transient() {
        HandlerError::retry(error)
    } else {
        HandlerError::fatal(error)
    }
}

async fn with_keepalive<T>(delivery: &Delivery, work: impl Future<Output = T>) -> T {
    tokio::pin!(work);
    let mut ticker = tokio::time::interval(KEEPALIVE);
    ticker.tick().await;
    loop {
        tokio::select! {
            result = &mut work => return result,
            _ = ticker.tick() => delivery.in_progress().await,
        }
    }
}

impl DigestJobs {
    async fn build(
        &self,
        delivery: &Delivery,
        envelope: &Envelope<DigestBuildJob>,
    ) -> HandlerResult {
        if self.already_done(&envelope.id).await? {
            note("redelivered", true);
            skipped();
            return Ok(());
        }
        let built = with_keepalive(
            delivery,
            server_digest::build(&self.deps, &envelope.payload, &envelope.id),
        )
        .await;
        let id = built.map_err(classify)?;
        note("digest_id", id);
        self.mark_done(&envelope.id).await;
        Ok(())
    }

    async fn rewrite(
        &self,
        delivery: &Delivery,
        envelope: &Envelope<DigestRewriteJob>,
    ) -> HandlerResult {
        if self.already_done(&envelope.id).await? {
            note("redelivered", true);
            skipped();
            return Ok(());
        }
        let rewritten = with_keepalive(
            delivery,
            server_digest::rewrite(&self.deps, &envelope.payload),
        )
        .await;
        rewritten.map_err(classify)?;
        self.mark_done(&envelope.id).await;
        Ok(())
    }
}

#[async_trait]
impl Handler for DigestJobs {
    async fn handle(&self, delivery: &Delivery) -> HandlerResult {
        match delivery.subject.as_str() {
            subjects::JOB_DIGEST_BUILD => {
                let envelope = delivery.envelope::<DigestBuildJob>()?;
                let span = process!(
                    "agent.digest_job",
                    kind = "build",
                    requested_by = %envelope.payload.requested_by
                );
                observe(span, self.build(delivery, &envelope)).await
            }
            subjects::JOB_DIGEST_REWRITE => {
                let envelope = delivery.envelope::<DigestRewriteJob>()?;
                let span = process!(
                    "agent.digest_job",
                    kind = "rewrite",
                    digest_id = envelope.payload.digest_id,
                    requested_by = %envelope.payload.requested_by
                );
                observe(span, self.rewrite(delivery, &envelope)).await
            }
            other => Err(HandlerError::fatal(format!(
                "the agent does not handle {other}"
            ))),
        }
    }
}

#[cfg(test)]
mod tests;

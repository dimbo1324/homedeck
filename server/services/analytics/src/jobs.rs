//! The JOBS consumer (`analytics-jobs`): `job.rollups` and `job.hot`. Both recompute a
//! period from scratch, so a redelivered job writes the same rows again.

use std::time::Duration;

use async_trait::async_trait;
use server_common::bus::{Delivery, Handler, HandlerError, HandlerResult};
use server_common::config::HotConfig;
use server_common::events::PeriodJob;
use server_common::logging::observe;
use server_common::process;
use server_common::subjects::{JOB_HOT, JOB_ROLLUPS};
use sqlx::PgPool;
use tokio_util::sync::CancellationToken;

use crate::error::AnalyticsError;
use crate::{hot, rollups};

/// A hot run reads a month of messages; it must outlive the default acknowledgement wait.
pub const JOBS_ACK_WAIT: Duration = Duration::from_secs(15 * 60);

pub struct JobsHandler {
    pool: PgPool,
    hot: HotConfig,
    cancel: CancellationToken,
}

impl JobsHandler {
    pub fn new(pool: PgPool, hot: HotConfig, cancel: CancellationToken) -> Self {
        Self { pool, hot, cancel }
    }
}

#[async_trait]
impl Handler for JobsHandler {
    async fn handle(&self, delivery: &Delivery) -> HandlerResult {
        let subject = delivery.subject.as_str();
        if subject != JOB_ROLLUPS && subject != JOB_HOT {
            return Ok(());
        }
        let envelope = delivery.envelope::<PeriodJob>()?;
        let job = envelope.payload;
        let outcome = if subject == JOB_ROLLUPS {
            let span = process!("analytics.rollups", requested_by = %job.requested_by);
            observe(span, rollups::run(&self.pool, job.from, job.to)).await
        } else {
            let span = process!("analytics.hot", requested_by = %job.requested_by);
            observe(
                span,
                hot::run(&self.pool, &self.hot, &job, &self.cancel, delivery),
            )
            .await
        };
        match outcome {
            Ok(()) => Ok(()),
            Err(AnalyticsError::Stopping) => Err(HandlerError::retry("the service is stopping")),
            Err(error) => Err(error.into_handler()),
        }
    }
}

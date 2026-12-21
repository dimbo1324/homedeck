//! The `indexer-jobs` consumer: `job.reindex` (F-IDX-7) and `job.reconcile` (F-IDX-8).
//!
//! Both only change bookkeeping and wake the poller: a reindex resets the progress marks so
//! the parts are read again whole (every write is an upsert, so nothing is lost while it
//! runs), and a reconcile resets the parts whose accounting disagrees with the database.
//! With several storage parts a reindex is read from the oldest part to the newest, which the
//! pass does by itself: sealed parts first, the active part last, so the newest version wins.

use std::sync::Arc;

use async_trait::async_trait;
use jiff::Timestamp;
use server_common::bus::{Delivery, Handler, HandlerError, HandlerResult};
use server_common::events::{PeriodJob, ReindexJob};
use server_common::logging::{note, observe};
use server_common::process;
use server_common::subjects;

use crate::engine::Engine;
use crate::reconcile;
use crate::store::progress;

pub(crate) struct JobsHandler {
    engine: Arc<Engine>,
}

impl JobsHandler {
    pub(crate) fn new(engine: Arc<Engine>) -> Self {
        Self { engine }
    }

    pub(crate) async fn reindex(&self, job: ReindexJob) -> HandlerResult {
        let span =
            process!("indexer.reindex", chat_id = job.chat_id, requested_by = %job.requested_by);
        observe(span, async {
            let month = job
                .from
                .map(|at: Timestamp| at.strftime("%Y-%m").to_string());
            let _guard = self.engine.exclusive().await;
            let parts = progress::reset_scope(&self.engine.pool, job.chat_id, month.as_deref())
                .await
                .map_err(HandlerError::retry)?;
            drop(_guard);
            self.engine.forget_sealed();
            note("parts", parts);
            self.engine.wake();
            Ok(())
        })
        .await
    }

    pub(crate) async fn reconcile(&self) -> HandlerResult {
        observe(process!("indexer.reconcile"), async {
            let _guard = self.engine.exclusive().await;
            let report = reconcile::run(&self.engine)
                .await
                .map_err(HandlerError::retry)?;
            drop(_guard);
            note("chats", report.chats);
            note("mismatched_parts", report.mismatched_parts);
            note("lagging_parts", report.lagging_parts);
            if report.mismatched_parts > 0 {
                self.engine.wake();
            }
            Ok(())
        })
        .await
    }
}

#[async_trait]
impl Handler for JobsHandler {
    async fn handle(&self, delivery: &Delivery) -> HandlerResult {
        match delivery.subject.as_str() {
            subjects::JOB_REINDEX => {
                let envelope = delivery.envelope::<ReindexJob>()?;
                self.reindex(envelope.payload).await
            }
            subjects::JOB_RECONCILE => {
                delivery.envelope::<PeriodJob>()?;
                self.reconcile().await
            }
            other => Err(HandlerError::fatal(format!("no handler for {other}"))),
        }
    }
}

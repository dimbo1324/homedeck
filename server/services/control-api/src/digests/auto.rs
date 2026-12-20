//! Automatic publication: a draft gets a `publish_at` when it appears in auto mode, and a
//! loop approves the drafts whose time has come, unless the owner rejected them first.

use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use jiff::Timestamp;
use serde_json::json;
use server_common::bus::{
    ConsumerSpec, Delivery, Handler, HandlerError, HandlerResult, run_consumer,
};
use server_common::config::DigestMode;
use server_common::events::DigestEvent;
use server_common::subjects;
use server_db::failed_jobs::PgFailedJobs;

use super::routes;
use super::store;
use crate::effective;
use crate::state::AppState;

const CONSUMER: &str = "control-digest";
const CHECK_EVERY: Duration = Duration::from_secs(60);
const AUTO_ACTOR: &str = "system:auto";

struct DraftHandler {
    state: AppState,
}

#[async_trait]
impl Handler for DraftHandler {
    async fn handle(&self, delivery: &Delivery) -> HandlerResult {
        let envelope = delivery.envelope::<DigestEvent>()?;
        let settings = effective::load(&self.state)
            .await
            .map_err(HandlerError::retry)?;
        if settings.digest_mode != DigestMode::Auto {
            return Ok(());
        }
        store::schedule_auto_publish(
            &self.state.pool,
            envelope.payload.digest_id,
            settings.auto_publish_after_hours,
        )
        .await
        .map_err(HandlerError::retry)?;
        Ok(())
    }
}

/// Sets `publish_at` on every new draft while the mode is auto.
pub(crate) async fn run_draft_consumer(state: AppState) {
    let spec = ConsumerSpec::new(
        subjects::STREAM_DIGEST.name,
        CONSUMER,
        &[subjects::DIGEST_DRAFT],
    );
    let handler = Arc::new(DraftHandler {
        state: state.clone(),
    });
    let failed = Arc::new(PgFailedJobs(state.pool.clone()));
    if let Err(error) = run_consumer(&state.bus, spec, handler, failed, state.cancel.clone()).await
    {
        tracing::error!(%error, "the draft consumer stopped");
    }
}

pub(crate) async fn run_publish_loop(state: AppState) {
    let mut ticker = tokio::time::interval(CHECK_EVERY);
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        tokio::select! {
            () = state.cancel.cancelled() => return,
            _ = ticker.tick() => {}
        }
        if let Err(error) = publish_due(&state).await {
            tracing::warn!(%error, "the auto-publish pass failed");
        }
    }
}

pub(crate) async fn publish_due(state: &AppState) -> Result<(), server_db::DbError> {
    if effective::load(state).await?.digest_mode != DigestMode::Auto {
        return Ok(());
    }
    for id in store::auto_due(&state.pool, Timestamp::now()).await? {
        if state.cancel.is_cancelled() {
            return Ok(());
        }
        let Some(row) = store::approve_draft(&state.pool, id, AUTO_ACTOR).await? else {
            continue;
        };
        let audited = server_db::audit::record(
            &state.pool,
            AUTO_ACTOR,
            "scheduler",
            "digest.auto_approve",
            json!({ "digest_id": id }),
            "ok",
        )
        .await;
        if let Err(error) = audited {
            tracing::warn!(%error, "could not audit an automatic approval");
        }
        if let Err(failure) = routes::emit_approved(state, &row).await {
            tracing::error!(
                digest_id = id,
                ?failure,
                "an auto-approved digest could not be announced; publish it by hand"
            );
        }
    }
    Ok(())
}

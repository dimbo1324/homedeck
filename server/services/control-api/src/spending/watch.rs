//! The spending watch: every minute it reads today's ledger and tells the owner, through the
//! bot's alert path, when a paid alias nears or reaches its limit and when the free model
//! chain runs out or recovers. What it said is kept in `settings`, so a restart does not say
//! it twice.

use std::time::Duration;

use server_common::logging::{note, observe, skipped, trace_id};
use server_common::process;
use server_db::settings::{self, keys};

use super::decision::{Action, Memory, decide};
use crate::reports::ReportError;
use crate::state::AppState;

const EVERY: Duration = Duration::from_secs(60);

pub(crate) async fn run(state: AppState) {
    let mut ticker = tokio::time::interval(EVERY);
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        tokio::select! {
            () = state.cancel.cancelled() => return,
            _ = ticker.tick() => {}
        }
        trace_id::scope(trace_id::current_or_new(), check(&state)).await;
    }
}

pub(crate) async fn check(state: &AppState) {
    let span = process!("control.spending_watch");
    if let Err(error) = observe(span, look(state)).await {
        tracing::warn!(%error, "the spending watch could not finish a pass");
    }
}

async fn look(state: &AppState) -> Result<(), ReportError> {
    let report = super::report(state).await?;
    let before = match settings::get::<Memory>(&state.pool, keys::SPENDING_WATCH_STATE).await {
        Ok(found) => found.unwrap_or_default(),
        Err(error) => {
            tracing::warn!(%error, "could not read what the spending watch said before");
            Memory::default()
        }
    };
    let mut memory = before.clone().rolled(&report.day);
    let due = decide(&report, &memory);
    let mut raised = 0_u32;
    for action in &due {
        if raise(state, action).await {
            memory.remember(action);
            raised += 1;
        }
    }
    if memory != before
        && let Err(error) = settings::set(&state.pool, keys::SPENDING_WATCH_STATE, &memory).await
    {
        tracing::warn!(%error, "could not record what the spending watch said");
    }
    note("raised", raised);
    if due.is_empty() {
        skipped();
    }
    Ok(())
}

async fn raise(state: &AppState, action: &Action) -> bool {
    let span = process!("control.alert", alert = action.code());
    let sent = observe(
        span,
        state.bus.alert(
            action.level(),
            action.code(),
            action.text(),
            action.details(),
        ),
    )
    .await;
    match sent {
        Ok(()) => true,
        Err(error) => {
            tracing::warn!(%error, alert = action.code(), "could not raise the spending alert");
            false
        }
    }
}

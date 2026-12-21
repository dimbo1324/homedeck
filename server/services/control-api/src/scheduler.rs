//! The scheduler (spec F-SCH-1): a tick every 30 s runs what is due; state and the misfire
//! policy live in `schedules`. A gap between two ticks longer than the heartbeat's sleep gap
//! means the machine slept with this process frozen, and goes to the wake-up procedure
//! instead of the ordinary run.

use std::time::Duration;

use jiff::Timestamp;
use server_common::heartbeat::SLEEP_GAP;
use server_common::logging::{note, observe, skipped, trace_id};
use server_common::process;
use server_db::DbError;

use crate::jobs;
use crate::schedules;
use crate::state::AppState;
use crate::wake;

const TICK: Duration = Duration::from_secs(30);

/// Runs until shutdown. `startup_gap` is the downtime found at start: the wake-up
/// procedure runs first, then the ticks begin.
pub(crate) async fn run(state: AppState, startup_gap: Option<Timestamp>) {
    if let Some(down_since) = startup_gap {
        trace_id::scope(trace_id::current_or_new(), wake::handle(&state, down_since)).await;
    }
    let mut ticker = tokio::time::interval(TICK);
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut last_tick = Timestamp::now();
    loop {
        tokio::select! {
            () = state.cancel.cancelled() => return,
            _ = ticker.tick() => {}
        }
        let now = Timestamp::now();
        if is_sleep_gap(last_tick, now) {
            trace_id::scope(trace_id::current_or_new(), wake::handle(&state, last_tick)).await;
            last_tick = Timestamp::now();
            continue;
        }
        last_tick = now;
        trace_id::scope(trace_id::current_or_new(), run_due(&state, now)).await;
    }
}

pub(crate) async fn run_due(state: &AppState, now: Timestamp) {
    let span = process!(debug, "control.schedule_tick");
    if let Err(error) = observe(span, start_due(state, now)).await {
        tracing::error!(%error, "could not read the due schedules");
    }
}

async fn start_due(state: &AppState, now: Timestamp) -> Result<(), DbError> {
    let due = schedules::due(&state.pool, now).await?;
    if due.is_empty() {
        skipped();
        return Ok(());
    }
    note("due", due.len());
    let mut started = 0;
    for row in due {
        let Some(cron) = row.cron() else {
            tracing::error!(job = %row.name, "a schedule holds a cron expression that does not parse");
            continue;
        };
        let zone = row.zone(&state.zone);
        let scheduled_for = row.next().unwrap_or(now);
        let next = cron.next_after(now, &zone);
        match schedules::claim(&state.pool, &row.name, row.next(), next).await {
            Ok(true) => {}
            Ok(false) => continue,
            Err(error) => {
                tracing::error!(job = %row.name, %error, "could not claim a due run");
                continue;
            }
        }
        let event_id = jobs::scheduled_event_id(&row.name, scheduled_for);
        jobs::spawn(state, row, event_id, "scheduler".to_string());
        started += 1;
    }
    note("started", started);
    Ok(())
}

/// Whether the time between two ticks is longer than the sleep gap: the machine slept with
/// this process frozen.
pub(crate) fn is_sleep_gap(last_tick: Timestamp, now: Timestamp) -> bool {
    u64::try_from(now.as_second() - last_tick.as_second())
        .is_ok_and(|gap| gap > SLEEP_GAP.as_secs())
}

#[cfg(test)]
mod tests;

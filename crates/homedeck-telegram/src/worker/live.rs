//! The live phase: events into the buffer, the buffer onto the disk, and the periodic
//! reconcile that returns to catch-up.

use std::rc::Rc;
use std::time::Duration;

use homedeck_chats::state::Phase;
use homedeck_chats::{Record, UtcSeconds};

use crate::clock::SECONDS_PER_MINUTE;
use crate::events::Level;
use crate::gateway::TelegramGateway;
use crate::halt::HaltResult;
use crate::worker::ChatWorker;
use crate::worker::buffer::events_to_records;

impl<G: TelegramGateway + 'static> ChatWorker<G> {
    pub(crate) async fn live(self: &Rc<Self>) -> HaltResult<Phase> {
        self.set_phase(Phase::Live).await?;
        self.ensure_tail(false);
        self.verify_affected().await?;
        let live = self.env.settings.live.clone();
        let reconcile = i64::try_from(
            live.reconcile_every_minutes
                .saturating_mul(SECONDS_PER_MINUTE),
        )
        .unwrap_or(i64::MAX / 2);
        let next_reconcile = UtcSeconds(self.now().0 + reconcile);
        loop {
            let mut changes = self.signals.subscribe();
            self.signals.raise_if_interrupted()?;
            if self.signals.paused() {
                self.park_live().await?;
                return Ok(Phase::CatchUp);
            }
            if let Some(error) = self.take_tail_error() {
                return Err(error);
            }
            if self.signals.take_tail_check() {
                self.ensure_tail(true);
            }
            if self.recheck_requested.get() && self.backfill_finished() {
                self.do_recheck().await?;
            }
            let flush_at = self.buffer.borrow().deadline(&live);
            let until = flush_at.map_or(next_reconcile, |at| at.min(next_reconcile));
            self.wait_event(until, &mut changes).await;

            let now = self.now();
            let dropped = self.buffer.borrow_mut().take_dropped();
            if dropped > 0 {
                self.log(
                    Level::Warning,
                    format!("{dropped} live events were lost; catching up instead"),
                );
                self.recheck_requested.set(true);
                self.flush().await?;
                return Ok(Phase::CatchUp);
            }
            if self.buffer.borrow().due(now, &live) {
                self.flush().await?;
            }
            if now >= next_reconcile {
                self.flush().await?;
                return Ok(Phase::CatchUp);
            }
        }
    }

    async fn park_live(&self) -> HaltResult<()> {
        self.flush().await?;
        self.checkpoint(None).await
    }

    fn backfill_finished(&self) -> bool {
        let state = self
            .state
            .borrow()
            .clone()
            .or_else(|| self.store.load().ok().flatten());
        state.is_some_and(|state| state.backfill.done)
    }

    /// Takes events into the buffer until one arrives, a flag changes, or `until` passes.
    async fn wait_event(&self, until: UtcSeconds, changes: &mut tokio::sync::watch::Receiver<u64>) {
        let seconds = u64::try_from((until.0 - self.now().0).max(0)).unwrap_or(0);
        let mut receiver = self.receiver.lock().await;
        let first = tokio::select! {
            event = receiver.recv() => event,
            () = tokio::time::sleep(Duration::from_secs(seconds)) => None,
            _ = changes.changed() => None,
        };
        let now = self.now();
        if let Some(event) = first {
            self.queued.set(self.queued.get().saturating_sub(1));
            self.buffer.borrow_mut().take(event, now);
        }
        while let Ok(event) = receiver.try_recv() {
            self.queued.set(self.queued.get().saturating_sub(1));
            self.buffer.borrow_mut().take(event, now);
        }
    }

    pub(crate) fn drain(&self) {
        let Ok(mut receiver) = self.receiver.try_lock() else {
            return;
        };
        let now = self.now();
        while let Ok(event) = receiver.try_recv() {
            self.queued.set(self.queued.get().saturating_sub(1));
            self.buffer.borrow_mut().take(event, now);
        }
    }

    /// Writes the buffer.
    pub(crate) async fn flush(&self) -> HaltResult<()> {
        let _guard = self.lock.lock().await;
        if self.buffer.borrow().len() == 0 {
            return Ok(());
        }
        let events = self.buffer.borrow_mut().pop_all();
        let now = self.now();
        let state = match self.state_for_flush().await {
            Ok(Some(state)) => state,
            Ok(None) => {
                self.log(
                    Level::Warning,
                    format!("dropped {} buffered events: no state", events.len()),
                );
                return Ok(());
            }
            Err(error) => {
                self.buffer.borrow_mut().requeue(events, now);
                return Err(error);
            }
        };
        let records = events_to_records(
            &events,
            state.last_id,
            state.floor_id,
            &self.env.settings.events,
            self.chat.chat_id,
            now,
            &self.recent.borrow(),
        );
        let ids: Vec<i64> = records
            .iter()
            .filter_map(|record| match record {
                Record::Message(message) => Some(message.msg_id),
                _ => None,
            })
            .collect();
        match self.store.write_live(&state, records).await {
            Ok(written) => {
                self.recent.borrow_mut().add(ids);
                self.adopt(written);
                Ok(())
            }
            Err(error) => {
                self.suspect.set(true);
                self.buffer.borrow_mut().requeue(events, now);
                Err(error)
            }
        }
    }

    /// The data may have been written before a failed state save: realign from the files.
    async fn state_for_flush(&self) -> HaltResult<Option<homedeck_chats::state::ChatState>> {
        if self.suspect.get() && self.store.resolve_folder()?.is_dir() {
            let state = self.store.recover(&self.chat.title).await?;
            self.suspect.set(false);
            return Ok(Some(state));
        }
        Ok(self.store.load()?)
    }
}

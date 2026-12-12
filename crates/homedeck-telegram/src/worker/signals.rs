//! The control flags of one chat worker. Only the handle's methods set them; the phases read
//! them at safe points.

use std::cell::Cell;
use std::rc::Rc;

use tokio::sync::watch;

use crate::halt::{Halt, HaltResult};

pub(crate) struct Signals {
    stopping: Cell<bool>,
    paused: Cell<bool>,
    backfill_paused: Cell<bool>,
    refetch: Cell<bool>,
    pause_decided: Cell<bool>,
    tail_check: Cell<bool>,
    /// Set by the first `PEER_FLOOD` of any chat: every history download holds still.
    account_limited: Rc<Cell<bool>>,
    changed: watch::Sender<u64>,
}

impl Signals {
    pub(crate) fn new(account_limited: Rc<Cell<bool>>) -> Self {
        Self {
            stopping: Cell::new(false),
            paused: Cell::new(false),
            backfill_paused: Cell::new(false),
            refetch: Cell::new(false),
            pause_decided: Cell::new(false),
            tail_check: Cell::new(false),
            account_limited,
            changed: watch::channel(0).0,
        }
    }

    fn bump(&self) {
        self.changed.send_modify(|version| *version += 1);
    }

    pub(crate) fn subscribe(&self) -> watch::Receiver<u64> {
        self.changed.subscribe()
    }

    /// Waits until `condition` holds; wakes on every change of a flag.
    pub(crate) async fn wait_until(&self, condition: impl Fn(&Self) -> bool) {
        let mut changes = self.changed.subscribe();
        while !condition(self) {
            if changes.changed().await.is_err() {
                return;
            }
        }
    }

    pub(crate) fn pause(&self) {
        self.pause_decided.set(true);
        self.paused.set(true);
        self.bump();
    }

    pub(crate) fn resume(&self) {
        self.pause_decided.set(true);
        self.paused.set(false);
        self.bump();
    }

    /// Keeps a pause that an earlier run recorded, unless the owner has already decided.
    pub(crate) fn restore_pause(&self) {
        if !self.pause_decided.get() {
            self.pause();
        }
    }

    pub(crate) fn pause_backfill(&self) {
        self.backfill_paused.set(true);
        self.bump();
    }

    pub(crate) fn resume_backfill(&self) {
        self.backfill_paused.set(false);
        self.tail_check.set(true);
        self.bump();
    }

    pub(crate) fn request_refetch(&self) {
        self.refetch.set(true);
        self.bump();
    }

    pub(crate) fn clear_refetch(&self) {
        self.refetch.set(false);
        self.bump();
    }

    pub(crate) fn stop(&self) {
        self.stopping.set(true);
        self.bump();
    }

    pub(crate) fn poke(&self) {
        self.bump();
    }

    pub(crate) fn stopping(&self) -> bool {
        self.stopping.get()
    }

    pub(crate) fn paused(&self) -> bool {
        self.paused.get()
    }

    pub(crate) fn refetch_requested(&self) -> bool {
        self.refetch.get()
    }

    pub(crate) fn backfill_held(&self) -> bool {
        self.paused.get() || self.backfill_paused.get() || self.account_limited.get()
    }

    pub(crate) fn take_tail_check(&self) -> bool {
        self.tail_check.replace(false)
    }

    pub(crate) fn raise_if_interrupted(&self) -> HaltResult<()> {
        if self.stopping.get() {
            return Err(Halt::Stop);
        }
        if self.refetch.get() {
            return Err(Halt::Refetch);
        }
        Ok(())
    }

    /// Open when nothing holds the history download; a stop or a refetch opens it too, so a
    /// waiting download can notice them.
    pub(crate) fn backfill_open(&self) -> bool {
        !self.backfill_held() || self.stopping.get() || self.refetch.get()
    }

    pub(crate) async fn wait_backfill_open(&self) -> HaltResult<()> {
        self.wait_until(Self::backfill_open).await;
        self.raise_if_interrupted()
    }
}

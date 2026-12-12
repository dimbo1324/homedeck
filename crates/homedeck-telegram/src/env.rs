//! What every task of one run shares: the gateway, the settings, the clock, the notifier.

use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use crate::clock::SharedClock;
use crate::events::Notifier;
use crate::gateway::TelegramGateway;
use crate::io::IoMode;
use crate::settings::TelegramSettings;
use crate::slots::BackfillSlots;
use crate::worker::buffer::{MAX_AFFECTED_IDS, MAX_PENDING_EVENTS, RECENT_IDS};

/// Sizes the design fixes; tests lower them to reach a limit with a few records.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Limits {
    pub max_pending_events: usize,
    pub recent_ids: usize,
    pub affected_ids: usize,
    pub head_flush_records: usize,
    pub tail_flush_records: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_pending_events: MAX_PENDING_EVENTS,
            recent_ids: RECENT_IDS,
            affected_ids: MAX_AFFECTED_IDS,
            head_flush_records: 5_000,
            tail_flush_records: 20_000,
        }
    }
}

pub(crate) struct Env<G> {
    pub gateway: Rc<G>,
    pub settings: Rc<TelegramSettings>,
    pub clock: SharedClock,
    pub root: PathBuf,
    pub slots: Rc<BackfillSlots>,
    pub notifier: Notifier,
    pub io: IoMode,
    pub limits: Limits,
    pub account_limited: Rc<Cell<bool>>,
}

impl<G: TelegramGateway> Env<G> {
    pub(crate) fn pause_between_requests(&self) -> Duration {
        Duration::from_secs_f64(self.settings.backfill.pause_between_requests_sec.max(0.0))
    }

    pub(crate) fn clock_seconds(&self) -> i64 {
        use homedeck_chats::writer::Clock;
        self.clock.now().0
    }

    pub(crate) fn pause_between_chats(&self) -> Duration {
        Duration::from_secs_f64(self.settings.backfill.pause_between_chats_sec.max(0.0))
    }
}

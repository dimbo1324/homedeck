use homedeck_chats::state::{ChatState, Phase};
use homedeck_chats::time::UtcSeconds;
use homedeck_chats::{Record, reader::iter_part_records};

use crate::gateway::TelegramGateway;
use crate::status::{BackfillKind, BackfillView, ChatStatus, backfill_progress};
use crate::worker::ChatWorker;

impl<G: TelegramGateway + 'static> ChatWorker<G> {
    fn backfill_view(&self, state: Option<&ChatState>) -> BackfillView {
        let tail = self.tail.borrow();
        let progress = state.and_then(backfill_progress);
        let slots = &self.env.slots;
        let kind = if self.phase.get() == Phase::NoAccess {
            BackfillKind::NoAccess
        } else if state.is_some_and(|state| state.backfill.done) {
            if state.is_some_and(|state| state.floor_reason.as_deref() == Some("disk")) {
                BackfillKind::DiskStopped
            } else {
                BackfillKind::Done
            }
        } else if self.signals.backfill_held() {
            BackfillKind::Paused
        } else if tail.retry_at.is_some() {
            BackfillKind::Retrying
        } else if slots.waiting().contains(&self.chat.chat_id) {
            BackfillKind::Waiting
        } else if slots.holders().contains(&self.chat.chat_id) {
            BackfillKind::Running
        } else {
            BackfillKind::Idle
        };
        BackfillView {
            kind,
            progress,
            month: tail.month.clone(),
            retry_at: tail.retry_at,
            detail: tail.detail.clone(),
        }
    }

    /// The first message's date of the oldest part. Reads at most one line.
    fn oldest_date(&self, state: &ChatState) -> Option<UtcSeconds> {
        let folder = self.store.resolve_folder().ok()?;
        state.chunks.keys().find_map(|key| {
            let records = iter_part_records(&folder.join(format!("{key}.jsonl"))).ok()?;
            records
                .map_while(Result::ok)
                .find_map(|record| match record {
                    Record::Message(message) => Some(message.date),
                    _ => None,
                })
        })
    }

    pub(crate) fn status(&self) -> ChatStatus {
        let state = self
            .store
            .load()
            .ok()
            .flatten()
            .or_else(|| self.state.borrow().clone());
        let tail_failure = self.tail.borrow().failure.clone();
        ChatStatus {
            chat_id: self.chat.chat_id,
            title: self.chat.title.clone(),
            phase: state.as_ref().map_or_else(
                || self.phase.get().as_str().to_string(),
                |state| state.phase.clone(),
            ),
            last_id: state.as_ref().map_or(0, |state| state.last_id),
            records: state.as_ref().map_or(0, ChatState::total_records),
            newest_date: state.as_ref().and_then(|state| state.newest_date),
            oldest_date: state.as_ref().and_then(|state| self.oldest_date(state)),
            paused: self.signals.paused(),
            error: self.error.borrow().clone().or(tail_failure),
            last_contact_at: self.last_contact.get(),
            last_recheck_at: state.as_ref().and_then(|state| state.last_recheck_at),
            backfill: self.backfill_view(state.as_ref()),
            possible_loss_since: self.buffer.borrow().affected.overflowed_since(),
        }
    }
}

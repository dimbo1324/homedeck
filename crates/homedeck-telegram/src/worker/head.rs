//! Head backfill: the newest month. The Python version collected the whole month in a list
//! and wrote it at the end (defect A2); this one writes every `head_flush_records` messages
//! and remembers how far it got, so an interrupted download resumes from `oldest_done_id`.

use std::rc::Rc;

use homedeck_chats::MessageRecord;
use homedeck_chats::state::{BackfillState, ChatState, Phase};

use crate::events::Level;
use crate::gateway::{MAX_PAGE, TelegramGateway};
use crate::halt::HaltResult;
use crate::slots::SlotHolder;
use crate::worker::ChatWorker;

impl<G: TelegramGateway + 'static> ChatWorker<G> {
    /// The state a head backfill starts from, and whether it resumes an interrupted one.
    async fn head_start_state(&self) -> HaltResult<(ChatState, bool)> {
        let now = self.now();
        let backfill = BackfillState {
            started_at: Some(now),
            ..BackfillState::default()
        };
        if self.store.has_parts().await? {
            let state = self.store.recover(&self.chat.title).await?;
            let resumes = !self.refetching.get()
                && state.phase == Phase::HeadBackfill.as_str()
                && !state.backfill.done
                && state.backfill.head_id != 0
                && state.backfill.oldest_done_id != 0;
            if resumes {
                return Ok((state, true));
            }
            let reset = ChatState {
                phase: Phase::HeadBackfill.as_str().to_string(),
                floor_id: 0,
                floor_reason: None,
                backfill,
                ..state
            };
            return Ok((reset, false));
        }
        let fresh = ChatState::new(
            self.chat.chat_id,
            &self.chat.title,
            self.chat.username.as_deref(),
            now,
        );
        Ok((ChatState { backfill, ..fresh }, false))
    }

    pub(crate) async fn head_backfill(self: &Rc<Self>) -> HaltResult<()> {
        self.signals.clear_refetch();
        let (state, resuming) = {
            let _guard = self.lock.lock().await;
            let (state, resuming) = self.head_start_state().await?;
            let saved = self.store.save(&state)?;
            self.adopt(saved.clone());
            (saved, resuming)
        };
        self.refetching.set(false);
        self.phase.set(Phase::HeadBackfill);
        self.checkpoint(None).await?;

        let mut slot = SlotHolder::new(Rc::clone(&self.env.slots), self.chat.chat_id);
        slot.acquire().await;
        let head_id = if resuming {
            state.backfill.head_id
        } else {
            self.call(async || self.env.gateway.newest_id(self.chat.chat_id).await)
                .await?
        };
        if !resuming && head_id != 0 {
            let _guard = self.lock.lock().await;
            let mut state = self.store.require()?;
            state.backfill.head_id = head_id;
            let saved = self.store.save(&state)?;
            self.adopt(saved);
        }
        let mut month = resuming
            .then(|| {
                state
                    .chunks
                    .keys()
                    .next_back()
                    .and_then(|key| key.split_once('_'))
                    .map(|(month, _)| month.to_string())
            })
            .flatten();
        let mut before = resuming.then_some(state.backfill.oldest_done_id);
        let mut newest_seen = 0;
        let mut pending: Vec<MessageRecord> = Vec::new();
        let mut empty = head_id == 0;
        let page_size = self.env.settings.backfill.batch_size.min(MAX_PAGE);
        loop {
            if head_id == 0 {
                break;
            }
            let page = self
                .call(async || {
                    self.env
                        .gateway
                        .history_before(self.chat.chat_id, before, 0, page_size)
                        .await
                })
                .await?;
            self.touch();
            let Some(oldest) = page.last().map(|record| record.msg_id) else {
                break;
            };
            let mut older_month_reached = false;
            for record in page {
                let key = record.date.month_key();
                let current = month.get_or_insert_with(|| key.clone());
                if key < *current {
                    older_month_reached = true;
                    break;
                }
                newest_seen = newest_seen.max(record.msg_id);
                pending.push(record);
            }
            empty = false;
            before = Some(oldest);
            if pending.len() >= self.env.limits.head_flush_records || older_month_reached {
                self.flush_head(month.as_deref(), std::mem::take(&mut pending))
                    .await?;
            }
            if older_month_reached {
                break;
            }
            self.nap(self.env.pause_between_requests()).await?;
            self.checkpoint(Some(&mut slot)).await?;
        }
        self.flush_head(month.as_deref(), pending).await?;
        drop(slot);
        self.finish_head(head_id, newest_seen, empty).await
    }

    async fn flush_head(&self, month: Option<&str>, records: Vec<MessageRecord>) -> HaltResult<()> {
        let (Some(month), false) = (month, records.is_empty()) else {
            return Ok(());
        };
        let _guard = self.lock.lock().await;
        let mut state = self.store.require()?;
        let oldest = records
            .iter()
            .map(|record| record.msg_id)
            .min()
            .unwrap_or(0);
        let previous = state.backfill.oldest_done_id;
        state.backfill.oldest_done_id = if previous == 0 {
            oldest
        } else {
            previous.min(oldest)
        };
        let ids: Vec<i64> = records.iter().map(|record| record.msg_id).collect();
        let written = self.store.merge_month(&state, month, records).await?;
        let saved = if written == state {
            self.store.save(&state)?
        } else {
            written
        };
        self.recent.borrow_mut().add(ids);
        self.adopt(saved);
        Ok(())
    }

    async fn finish_head(&self, head_id: i64, newest_seen: i64, empty: bool) -> HaltResult<()> {
        let now = self.now();
        let _guard = self.lock.lock().await;
        let mut state = self.store.require()?;
        state.phase = Phase::CatchUp.as_str().to_string();
        state.last_id = state.last_id.max(head_id).max(newest_seen);
        state.backfill = if empty {
            BackfillState {
                done: true,
                head_id,
                oldest_done_id: 0,
                started_at: Some(now),
            }
        } else {
            BackfillState {
                done: false,
                head_id,
                oldest_done_id: state.backfill.oldest_done_id,
                started_at: Some(now),
            }
        };
        let saved = self.store.save(&state)?;
        self.adopt(saved);
        self.phase.set(Phase::CatchUp);
        self.log(Level::Info, "head backfill finished");
        Ok(())
    }
}

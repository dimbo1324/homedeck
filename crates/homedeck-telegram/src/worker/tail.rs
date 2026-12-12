//! Tail backfill: history below `backfill.oldest_done_id`, month by month, newest first, down
//! to `floor_id`. It runs beside the live loop and holds a backfill slot only while it talks
//! to Telegram. Every write reloads `state.json` under the chat's lock, so a floor or a
//! `done` set by a trim, the disk guard or "dig deeper" is never overwritten.

use std::rc::Rc;
use std::time::Duration;

use homedeck_chats::MessageRecord;
use homedeck_chats::UtcSeconds;
use homedeck_chats::state::ChatState;
use tokio::task::JoinHandle;

use crate::error::GatewayError;
use crate::events::Level;
use crate::gateway::{MAX_PAGE, TelegramGateway};
use crate::halt::{Halt, HaltResult};
use crate::slots::SlotHolder;
use crate::worker::ChatWorker;

const FAILURE_FIRST: Duration = Duration::from_secs(60);
const FAILURE_MAX: Duration = Duration::from_secs(3600);

#[derive(Default)]
pub(crate) struct TailSlot {
    task: Option<JoinHandle<()>>,
    error: Option<Halt>,
    pub(crate) failure: Option<String>,
    pub(crate) retry_at: Option<UtcSeconds>,
    pub(crate) detail: Option<String>,
    pub(crate) month: Option<String>,
}

impl<G: TelegramGateway + 'static> ChatWorker<G> {
    pub(crate) fn tail_running(&self) -> bool {
        self.tail
            .borrow()
            .task
            .as_ref()
            .is_some_and(|task| !task.is_finished())
    }

    pub(crate) fn ensure_tail(self: &Rc<Self>, reload: bool) {
        if self.tail_running() {
            return;
        }
        let state = if reload || self.state.borrow().is_none() {
            self.store.load().ok().flatten()
        } else {
            self.state.borrow().clone()
        };
        if state.is_some_and(|state| !state.backfill.done) {
            let worker = Rc::clone(self);
            let task = tokio::task::spawn_local(async move { worker.tail_task().await });
            self.tail.borrow_mut().task = Some(task);
        }
    }

    pub(crate) fn take_tail_error(&self) -> Option<Halt> {
        let mut tail = self.tail.borrow_mut();
        let error = tail.error.take();
        if error.is_some() {
            tail.task = None;
        }
        error
    }

    pub(crate) async fn cancel_tail(&self) {
        let task = {
            let mut tail = self.tail.borrow_mut();
            tail.error = None;
            tail.failure = None;
            tail.retry_at = None;
            tail.detail = None;
            tail.month = None;
            tail.task.take()
        };
        if let Some(task) = task {
            task.abort();
            let _ = task.await;
        }
    }

    async fn tail_task(self: Rc<Self>) {
        let mut delay = FAILURE_FIRST;
        loop {
            match self.tail_run().await {
                Ok(()) => {
                    let mut tail = self.tail.borrow_mut();
                    tail.failure = None;
                    tail.detail = None;
                    tail.retry_at = None;
                    drop(tail);
                    self.signals.poke();
                    return;
                }
                Err(Halt::Stop | Halt::Refetch) => return,
                Err(Halt::Gateway(GatewayError::PeerFlood)) => {
                    self.on_account_limited();
                    return;
                }
                Err(
                    error @ (Halt::State(_)
                    | Halt::Gateway(GatewayError::AccessLost | GatewayError::SessionRevoked)),
                ) => {
                    self.tail.borrow_mut().error = Some(error);
                    self.signals.poke();
                    return;
                }
                Err(other) => {
                    let code = other.code();
                    {
                        let mut tail = self.tail.borrow_mut();
                        tail.detail = Some(code.to_string());
                        tail.failure = Some(format!("tail: {code}"));
                        tail.retry_at = Some(UtcSeconds(
                            self.now().0 + i64::try_from(delay.as_secs()).unwrap_or(0),
                        ));
                    }
                    self.log(
                        Level::Warning,
                        format!(
                            "tail backfill failed ({code}); retrying in {} s",
                            delay.as_secs()
                        ),
                    );
                    if self.nap(delay).await.is_err() {
                        return;
                    }
                    self.tail.borrow_mut().retry_at = None;
                    delay = (delay * 2).min(FAILURE_MAX);
                }
            }
        }
    }

    async fn tail_run(&self) -> HaltResult<()> {
        loop {
            let state = self
                .store
                .load()?
                .ok_or(homedeck_chats::ChatsError::StateGone {
                    chat_id: self.chat.chat_id,
                })?;
            if state.backfill.done {
                return Ok(());
            }
            let offset = if state.backfill.oldest_done_id != 0 {
                state.backfill.oldest_done_id
            } else {
                state.floor_id
            };
            let floor = state.floor_id;
            if !(floor != 0 && floor >= offset) {
                let mut slot = SlotHolder::new(Rc::clone(&self.env.slots), self.chat.chat_id);
                slot.acquire().await;
                let walked = self.walk_months(&mut slot, offset, floor).await;
                self.tail.borrow_mut().month = None;
                drop(slot);
                walked?;
                self.nap(self.env.pause_between_chats()).await?;
            }
            if self.finish_tail(floor).await? {
                return Ok(());
            }
        }
    }

    async fn gate(&self, slot: &mut SlotHolder) -> HaltResult<()> {
        self.signals.raise_if_interrupted()?;
        if self.signals.backfill_open() {
            return Ok(());
        }
        slot.release();
        self.signals.wait_backfill_open().await?;
        slot.acquire().await;
        Ok(())
    }

    async fn walk_months(&self, slot: &mut SlotHolder, offset: i64, floor: i64) -> HaltResult<()> {
        let page_size = self.env.settings.backfill.batch_size.min(MAX_PAGE);
        let mut before = (offset != 0).then_some(offset);
        let mut month: Option<String> = None;
        let mut pending: Vec<MessageRecord> = Vec::new();
        loop {
            self.gate(slot).await?;
            let page = self
                .call(async || {
                    self.env
                        .gateway
                        .history_before(self.chat.chat_id, before, floor, page_size)
                        .await
                })
                .await?;
            self.touch();
            let Some(oldest) = page.last().map(|record| record.msg_id) else {
                break;
            };
            for record in page {
                let key = record.date.month_key();
                if let Some(current) = &month
                    && key < *current
                    && !pending.is_empty()
                {
                    self.write_tail(current, std::mem::take(&mut pending))
                        .await?;
                }
                if month.as_ref().is_none_or(|current| key < *current) {
                    self.tail.borrow_mut().month = Some(key.clone());
                    month = Some(key);
                }
                pending.push(record);
                if pending.len() >= self.env.limits.tail_flush_records
                    && let Some(current) = &month
                {
                    self.write_tail(current, std::mem::take(&mut pending))
                        .await?;
                }
            }
            before = Some(oldest);
            self.nap(self.env.pause_between_requests()).await?;
        }
        if let Some(current) = &month {
            self.write_tail(current, pending).await?;
        }
        Ok(())
    }

    async fn write_tail(&self, month: &str, records: Vec<MessageRecord>) -> HaltResult<()> {
        if records.is_empty() {
            return Ok(());
        }
        let _guard = self.lock.lock().await;
        let mut state = self.store.require()?;
        let kept: Vec<MessageRecord> = records
            .iter()
            .filter(|record| record.msg_id > state.floor_id)
            .cloned()
            .collect();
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
        let written = if kept.is_empty() {
            state.clone()
        } else {
            self.store.merge_month(&state, month, kept).await?
        };
        let saved = if written == state {
            self.store.save(&state)?
        } else {
            written
        };
        self.adopt(saved);
        Ok(())
    }

    /// Marks the backfill done, unless the floor was lowered below where this walk stopped
    /// ("dig deeper" while it ran): then another walk is needed.
    async fn finish_tail(&self, walked_to: i64) -> HaltResult<bool> {
        let _guard = self.lock.lock().await;
        let mut state: ChatState = self.store.require()?;
        if state.backfill.done {
            return Ok(true);
        }
        if state.floor_id < walked_to {
            return Ok(false);
        }
        state.backfill.done = true;
        let saved = self.store.save(&state)?;
        self.adopt(saved);
        self.log(Level::Info, "backfill is complete");
        Ok(true)
    }
}

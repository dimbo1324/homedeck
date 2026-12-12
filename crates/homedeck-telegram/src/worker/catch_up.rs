//! Catch-up: everything newer than `last_id`, oldest first, a page at a time.

use std::rc::Rc;

use homedeck_chats::state::Phase;
use homedeck_chats::{MessageRecord, Record};

use crate::gateway::{MAX_PAGE, TelegramGateway};
use crate::halt::HaltResult;
use crate::worker::ChatWorker;

impl<G: TelegramGateway + 'static> ChatWorker<G> {
    pub(crate) async fn catch_up(self: &Rc<Self>) -> HaltResult<()> {
        self.phase.set(Phase::CatchUp);
        self.checkpoint(None).await?;
        self.set_phase(Phase::CatchUp).await?;
        let mut after = self.store.require()?.last_id;
        let page_size = self.env.settings.backfill.batch_size.min(MAX_PAGE);
        loop {
            let page = self
                .call(async || {
                    self.env
                        .gateway
                        .history_after(self.chat.chat_id, after, page_size)
                        .await
                })
                .await?;
            self.touch();
            if let Some(newest) = page.iter().map(|record| record.msg_id).max() {
                after = after.max(newest);
            }
            if page.is_empty() {
                return Ok(());
            }
            self.write_batch(page).await?;
            self.nap(self.env.pause_between_requests()).await?;
            self.checkpoint(None).await?;
        }
    }

    async fn write_batch(&self, records: Vec<MessageRecord>) -> HaltResult<()> {
        if records.is_empty() {
            return Ok(());
        }
        let _guard = self.lock.lock().await;
        let state = self.store.require()?;
        let fresh: Vec<MessageRecord> = records
            .into_iter()
            .filter(|record| record.msg_id > state.last_id && record.msg_id > state.floor_id)
            .collect();
        if fresh.is_empty() {
            return Ok(());
        }
        let ids: Vec<i64> = fresh.iter().map(|record| record.msg_id).collect();
        let written = self
            .store
            .append(&state, fresh.into_iter().map(Record::Message).collect())
            .await?;
        self.recent.borrow_mut().add(ids);
        self.adopt(written);
        Ok(())
    }
}

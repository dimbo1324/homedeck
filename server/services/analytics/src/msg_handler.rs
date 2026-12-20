//! The MSG consumer (`analytics-msg`): `msg.ingested`, `msg.edited` and `msg.deleted`.
//!
//! Duplicates and discussions are upserts guarded by their own rows, so a redelivery changes
//! nothing. The counters are the one effect that is not: they are added last, after every
//! write succeeded, and only for an event id `event_dedup` has not seen.

use std::sync::Arc;

use async_trait::async_trait;
use server_common::bus::{Delivery, Handler, HandlerResult};
use server_common::events::{MsgDeleted, MsgEdited, MsgIngested};
use server_common::subjects::consumers::ANALYTICS_MSG;
use server_db::dedup;
use sqlx::PgPool;

use crate::counters::{Counters, Observation};
use crate::dups::DupIndex;
use crate::error::Result;
use crate::flush::Flusher;
use crate::locks::ChatLocks;
use crate::messages::{self, MessageRow};
use crate::threads;

pub struct MsgHandler {
    pool: PgPool,
    counters: Arc<Counters>,
    flusher: Arc<Flusher>,
    dups: DupIndex,
    locks: ChatLocks,
}

impl MsgHandler {
    pub fn new(pool: PgPool, counters: Arc<Counters>, flusher: Arc<Flusher>) -> Self {
        Self {
            dups: DupIndex::new(pool.clone()),
            pool,
            counters,
            flusher,
            locks: ChatLocks::default(),
        }
    }

    async fn ingested(&self, event_id: &str, event: &MsgIngested) -> Result<()> {
        let _chat = self.locks.lock(event.chat_id).await;
        let Some(row) =
            messages::fetch(&self.pool, event.chat_id, event.msg_id, Some(event.date)).await?
        else {
            return Ok(());
        };
        if !row.is_countable() {
            return Ok(());
        }
        self.dups.sync(&row).await?;
        let mut tx = self.pool.begin().await?;
        threads::assign(&mut tx, &row).await?;
        tx.commit().await?;

        if dedup::first_time(&self.pool, ANALYTICS_MSG, event_id).await? {
            self.counters.observe(&observation(&row));
        }
        self.flusher.flush_if_crowded().await;
        Ok(())
    }

    async fn edited(&self, event: &MsgEdited) -> Result<()> {
        let _chat = self.locks.lock(event.chat_id).await;
        let Some(row) =
            messages::fetch(&self.pool, event.chat_id, event.msg_id, Some(event.date)).await?
        else {
            return Ok(());
        };
        self.dups.sync(&row).await
    }

    async fn deleted(&self, event: &MsgDeleted) -> Result<()> {
        let _chat = self.locks.lock(event.chat_id).await;
        self.dups.remove(event.chat_id, &event.msg_ids).await?;
        let mut tx = self.pool.begin().await?;
        threads::remove(&mut tx, event.chat_id, &event.msg_ids).await?;
        tx.commit().await?;
        Ok(())
    }
}

fn observation(row: &MessageRow) -> Observation<'_> {
    Observation {
        chat_id: row.chat_id,
        at: row.at(),
        text: row.text.as_deref(),
        sender_id: row.sender_id,
        is_reply: row.reply_to.is_some(),
        views: i64::from(row.views.unwrap_or(0)),
        forwards: i64::from(row.forwards.unwrap_or(0)),
        reactions: i64::from(row.reactions_total.unwrap_or(0)),
    }
}

#[async_trait]
impl Handler for MsgHandler {
    async fn handle(&self, delivery: &Delivery) -> HandlerResult {
        let subject = delivery.subject.as_str();
        let outcome = if subject.starts_with("msg.ingested.") {
            let envelope = delivery.envelope::<MsgIngested>()?;
            self.ingested(&envelope.id, &envelope.payload).await
        } else if subject.starts_with("msg.edited.") {
            let envelope = delivery.envelope::<MsgEdited>()?;
            self.edited(&envelope.payload).await
        } else if subject.starts_with("msg.deleted.") {
            let envelope = delivery.envelope::<MsgDeleted>()?;
            self.deleted(&envelope.payload).await
        } else {
            Ok(())
        };
        outcome.map_err(crate::error::AnalyticsError::into_handler)
    }
}

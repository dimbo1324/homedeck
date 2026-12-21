//! The `indexer-enrich` consumer (spec F-IDX-6): stores what the linker found (it has no
//! database) and folds the text of media and linked pages into a message's `tsv`.
//!
//! Every effect is an upsert or a recomputation from the tables, so a redelivery is harmless.

use async_trait::async_trait;
use server_common::bus::{Delivery, Handler, HandlerError, HandlerResult};
use server_common::config::DEFAULT_LINK_PAGES_DAYS;
use server_common::events::EnrichDone;
use sqlx::PgPool;

use crate::store::{aux_text, links};

pub(crate) struct EnrichHandler {
    pool: PgPool,
    link_ttl_days: u32,
}

impl EnrichHandler {
    pub(crate) fn new(pool: PgPool) -> Self {
        Self {
            pool,
            link_ttl_days: DEFAULT_LINK_PAGES_DAYS,
        }
    }

    /// How long a fetched page is fresh (`[retention] link_pages_days`).
    pub(crate) fn with_link_ttl_days(mut self, days: u32) -> Self {
        self.link_ttl_days = days;
        self
    }

    async fn rebuild(&self, pairs: &[(i64, i64)]) -> HandlerResult {
        let mut conn = self.pool.acquire().await.map_err(HandlerError::retry)?;
        aux_text::rebuild(&mut conn, pairs)
            .await
            .map(|_| ())
            .map_err(HandlerError::retry)
    }

    /// Applies one enrichment result. Kinds the indexer does not store are ignored.
    pub(crate) async fn apply(&self, done: EnrichDone) -> HandlerResult {
        match done {
            EnrichDone::Transcript { media, .. }
            | EnrichDone::Ocr { media, .. }
            | EnrichDone::Vision { media, .. }
            | EnrichDone::Document { media, .. } => {
                self.rebuild(&[(media.chat_id, media.msg_id)]).await
            }
            EnrichDone::Link { link, internal } => {
                links::upsert_link(&self.pool, &link, self.link_ttl_days)
                    .await
                    .map_err(HandlerError::retry)?;
                if let Some(target) = internal {
                    links::set_internal(&self.pool, &link.url_hash, target.chat_id, target.msg_id)
                        .await
                        .map_err(HandlerError::retry)?;
                }
                let affected = links::messages_with_link(&self.pool, &link.url_hash)
                    .await
                    .map_err(HandlerError::retry)?;
                self.rebuild(&affected).await
            }
            _ => Ok(()),
        }
    }
}

#[async_trait]
impl Handler for EnrichHandler {
    async fn handle(&self, delivery: &Delivery) -> HandlerResult {
        let envelope = delivery.envelope::<EnrichDone>()?;
        self.apply(envelope.payload).await
    }
}

//! Writing the in-memory deltas to Postgres: the sketches (merged with what is stored), the
//! day's top-K terms in `term_daily`, and the day's line in `chat_daily`.

use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;

use jiff::civil::Date;
use server_common::logging::{note, observe, skipped, trace_id};
use server_common::process;
use sqlx::{PgConnection, PgPool};
use tokio_util::sync::CancellationToken;

use crate::counters::{Counters, DayDelta};
use crate::error::Result;
use crate::sketch::{CountMin, HyperLogLog, TopK};

const FLUSH_INTERVAL: Duration = Duration::from_secs(60);
const KIND_CMS: &str = "cms";
const KIND_TOPK: &str = "topk";
const KIND_AUTHORS: &str = "hll_authors";

/// Where a flushed delta goes: Postgres in production, a fake in tests.
#[async_trait]
pub trait DeltaStore: Send + Sync {
    async fn persist(&self, day: Date, chat_id: i64, delta: &DayDelta) -> Result<()>;
}

pub struct PgDeltaStore(pub PgPool);

#[async_trait]
impl DeltaStore for PgDeltaStore {
    async fn persist(&self, day: Date, chat_id: i64, delta: &DayDelta) -> Result<()> {
        persist(&self.0, day, chat_id, delta).await
    }
}

pub struct Flusher {
    store: Arc<dyn DeltaStore>,
    counters: Arc<Counters>,
    gate: tokio::sync::Mutex<()>,
    interval: Duration,
}

impl Flusher {
    pub fn new(pool: PgPool, counters: Arc<Counters>) -> Self {
        Self::with_store(Arc::new(PgDeltaStore(pool)), counters)
    }

    pub fn with_store(store: Arc<dyn DeltaStore>, counters: Arc<Counters>) -> Self {
        Self {
            store,
            counters,
            gate: tokio::sync::Mutex::new(()),
            interval: FLUSH_INTERVAL,
        }
    }

    pub fn with_interval(mut self, interval: Duration) -> Self {
        self.interval = interval;
        self
    }

    /// Every [`FLUSH_INTERVAL`] until `cancel` fires. The final flush belongs to the caller,
    /// after the consumers have stopped adding.
    pub async fn run(self: Arc<Self>, cancel: CancellationToken) {
        let mut ticker = tokio::time::interval(self.interval);
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        ticker.tick().await;
        loop {
            tokio::select! {
                () = cancel.cancelled() => return,
                _ = ticker.tick() => {
                    if let Err(error) = trace_id::scope(trace_id::current_or_new(), self.flush()).await {
                        tracing::warn!(%error, "flushing the counters failed; the deltas stay in memory");
                    }
                }
            }
        }
    }

    pub async fn flush_if_crowded(&self) {
        if self.counters.live() > crate::counters::MAX_LIVE_DELTAS
            && let Err(error) = self.flush().await
        {
            tracing::warn!(%error, "flushing the counters failed; the deltas stay in memory");
        }
    }

    /// Returns the first error after trying every delta; a delta that failed is put back.
    pub async fn flush(&self) -> Result<usize> {
        let _gate = self.gate.lock().await;
        let deltas = self.counters.take_all();
        let span = if deltas.is_empty() {
            process!(debug, "analytics.flush")
        } else {
            process!("analytics.flush")
        };
        observe(span, self.write(deltas)).await
    }

    async fn write(&self, deltas: Vec<((Date, i64), DayDelta)>) -> Result<usize> {
        if deltas.is_empty() {
            skipped();
            return Ok(0);
        }
        let mut written = 0usize;
        let mut first_error = None;
        for ((day, chat_id), delta) in deltas {
            match self.store.persist(day, chat_id, &delta).await {
                Ok(()) => written += 1,
                Err(error) => {
                    tracing::warn!(chat_id, %day, %error, "a counter delta was not written");
                    self.counters.restore((day, chat_id), delta);
                    first_error.get_or_insert(error);
                }
            }
        }
        note("deltas", written);
        match first_error {
            Some(error) => Err(error),
            None => Ok(written),
        }
    }
}

async fn persist(pool: &PgPool, day: Date, chat_id: i64, delta: &DayDelta) -> Result<()> {
    let day_text = day.to_string();
    let mut tx = pool.begin().await?;

    let cms = merged(
        load(&mut tx, &day_text, chat_id, KIND_CMS).await?,
        &delta.cms,
        chat_id,
        CountMin::decode,
        |stored, delta| stored.merge(delta),
    );
    let top = merged(
        load(&mut tx, &day_text, chat_id, KIND_TOPK).await?,
        &delta.top,
        chat_id,
        TopK::decode,
        |stored, delta| {
            stored.merge(delta);
            Ok(())
        },
    );
    let authors = merged(
        load(&mut tx, &day_text, chat_id, KIND_AUTHORS).await?,
        &delta.authors,
        chat_id,
        HyperLogLog::decode,
        |stored, delta| {
            stored.merge(delta);
            Ok(())
        },
    );

    save(&mut tx, &day_text, chat_id, KIND_CMS, &cms.encode()).await?;
    save(&mut tx, &day_text, chat_id, KIND_TOPK, &top.encode()).await?;
    save(&mut tx, &day_text, chat_id, KIND_AUTHORS, &authors.encode()).await?;

    let mut terms = Vec::new();
    let mut counts = Vec::new();
    for entry in top.top() {
        let count = entry
            .count
            .min(u64::from(cms.estimate(entry.term.as_bytes())));
        if count == 0 {
            continue;
        }
        terms.push(entry.term);
        counts.push(i32::try_from(count).unwrap_or(i32::MAX));
    }
    sqlx::query("DELETE FROM term_daily WHERE day = $1::date AND chat_id = $2")
        .bind(&day_text)
        .bind(chat_id)
        .execute(&mut *tx)
        .await?;
    sqlx::query(
        "INSERT INTO term_daily (day, chat_id, term, count)
         SELECT $1::date, $2, t.term, t.cnt FROM unnest($3::text[], $4::int4[]) AS t(term, cnt)
         ON CONFLICT (day, chat_id, term) DO UPDATE SET count = EXCLUDED.count",
    )
    .bind(&day_text)
    .bind(chat_id)
    .bind(&terms)
    .bind(&counts)
    .execute(&mut *tx)
    .await?;

    sqlx::query(
        "INSERT INTO chat_daily (day, chat_id, messages, authors, replies, views, forwards, reactions)
         VALUES ($1::date, $2, $3, $4, $5, $6, $7, $8)
         ON CONFLICT (day, chat_id) DO UPDATE SET
            messages = chat_daily.messages + EXCLUDED.messages,
            authors = GREATEST(chat_daily.authors, EXCLUDED.authors),
            replies = chat_daily.replies + EXCLUDED.replies,
            views = chat_daily.views + EXCLUDED.views,
            forwards = chat_daily.forwards + EXCLUDED.forwards,
            reactions = chat_daily.reactions + EXCLUDED.reactions",
    )
    .bind(&day_text)
    .bind(chat_id)
    .bind(clamp_i32(delta.messages))
    .bind(clamp_i32(authors.estimate()))
    .bind(clamp_i32(delta.replies))
    .bind(delta.views)
    .bind(delta.forwards)
    .bind(delta.reactions)
    .execute(&mut *tx)
    .await?;

    tx.commit().await?;
    Ok(())
}

fn clamp_i32(value: u64) -> i32 {
    i32::try_from(value).unwrap_or(i32::MAX)
}

/// The stored sketch merged with the delta. A stored value that cannot be read, or has
/// another shape, is replaced by the delta rather than blocking the day for good.
fn merged<S: Clone>(
    stored: Option<Vec<u8>>,
    delta: &S,
    chat_id: i64,
    decode: impl Fn(&[u8]) -> std::result::Result<S, crate::sketch::SketchError>,
    merge: impl Fn(&mut S, &S) -> std::result::Result<(), crate::sketch::SketchError>,
) -> S {
    let Some(bytes) = stored else {
        return delta.clone();
    };
    let outcome = decode(&bytes).and_then(|mut existing| {
        merge(&mut existing, delta)?;
        Ok(existing)
    });
    match outcome {
        Ok(combined) => combined,
        Err(error) => {
            tracing::warn!(chat_id, %error, "a stored sketch was unreadable and is replaced");
            delta.clone()
        }
    }
}

async fn load(
    conn: &mut PgConnection,
    day: &str,
    chat_id: i64,
    kind: &str,
) -> Result<Option<Vec<u8>>> {
    let row: Option<(Vec<u8>,)> = sqlx::query_as(
        "SELECT data FROM sketches WHERE day = $1::date AND chat_id = $2 AND kind = $3 FOR UPDATE",
    )
    .bind(day)
    .bind(chat_id)
    .bind(kind)
    .fetch_optional(&mut *conn)
    .await?;
    Ok(row.map(|(data,)| data))
}

async fn save(
    conn: &mut PgConnection,
    day: &str,
    chat_id: i64,
    kind: &str,
    data: &[u8],
) -> Result<()> {
    sqlx::query(
        "INSERT INTO sketches (day, chat_id, kind, data) VALUES ($1::date, $2, $3, $4)
         ON CONFLICT (day, chat_id, kind) DO UPDATE SET data = EXCLUDED.data",
    )
    .bind(day)
    .bind(chat_id)
    .bind(kind)
    .bind(data)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

#[cfg(test)]
mod tests;

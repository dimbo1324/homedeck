//! The spending guard (Q73 item 9): the day's tokens counted per alias and per the model that
//! really answered, a refusal of a paid call once the day's limit is reached, and the facts
//! about the free chain that the owner is warned from.
//!
//! The counting lives in a [`SpendingLedger`] that every service shares (Postgres, in
//! `server-db`), so the total is one number across the agent, the digests and the enricher
//! and survives a restart. [`crate::llm::LlmClient`] holds a [`Spending`]: it asks
//! [`Spending::admit`] before a call and tells [`Spending::record_reply`] or
//! [`Spending::record_failure`] after it. Nothing here sends an alert; the control API's watch
//! reads the same ledger and speaks (`server-handoff.md`, spending guard).
//!
//! A local alias is never limited. A cloud alias is limited only when `[spending]` calls it
//! paid and gives it a limit above zero. When the day's count cannot be read, a limited call
//! is refused: guessing "fine" is the one mistake that costs money, while a refusal only
//! steps the caller down to its local twin or skips the step.

use std::sync::Arc;

use async_trait::async_trait;
use jiff::Timestamp;
use jiff::tz::TimeZone;

use crate::config::SpendingConfig;
use crate::error::Result;
use crate::privacy::ModelAlias;

mod estimate;

pub use estimate::{estimate_completion_tokens, estimate_prompt_tokens};

/// Tokens one reply added to the day's count.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UsageRecord {
    /// `YYYY-MM-DD` in the counting zone.
    pub day: String,
    pub alias: String,
    /// The model that answered, as LiteLLM reports it; empty when it did not say.
    pub model: String,
    pub tokens_in: u64,
    pub tokens_out: u64,
    /// The tokens are an estimate: the reply carried no usage block.
    pub estimated: bool,
}

/// How a call to a cloud alias went, as far as its chain of models is concerned.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChainOutcome {
    /// Answered by the alias's own first model.
    Clean,
    /// Answered after LiteLLM tried at least `exhausted_after_fallbacks` other models.
    Degraded,
    /// No model of the chain answered: the gateway gave up with a 429 or a 5xx.
    Exhausted,
    /// The guard refused the call before it was made.
    Refused,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChainRecord {
    pub day: String,
    pub alias: String,
    pub outcome: ChainOutcome,
}

#[async_trait]
pub trait SpendingLedger: Send + Sync {
    /// Tokens (in plus out) used by `alias` on `day`, over every model that answered for it.
    async fn used_tokens(&self, day: &str, alias: &str) -> Result<u64>;

    /// Adds to the day's count atomically: concurrent adds are all counted.
    async fn add_usage(&self, record: &UsageRecord) -> Result<()>;

    async fn note_chain(&self, record: &ChainRecord) -> Result<()>;
}

/// Why a paid call was not made.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Refusal {
    #[error("the daily token limit of alias `{alias}` is reached: {used} of {limit}")]
    LimitReached {
        alias: String,
        used: u64,
        limit: u64,
    },
    #[error(
        "the day's token count of alias `{alias}` could not be read, so its paid call is refused"
    )]
    CountUnreadable { alias: String },
}

/// What the client knows of a reply that matters to the count.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReplyFacts {
    pub model: String,
    pub tokens_in: u64,
    pub tokens_out: u64,
    pub estimated: bool,
    /// LiteLLM's `x-litellm-attempted-fallbacks`; zero when the header is absent.
    pub fallbacks: u32,
}

#[derive(Clone)]
pub struct Spending {
    config: Arc<SpendingConfig>,
    zone: TimeZone,
    ledger: Arc<dyn SpendingLedger>,
}

impl std::fmt::Debug for Spending {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_struct("Spending").finish_non_exhaustive()
    }
}

/// The counting day of an instant, `YYYY-MM-DD` in `zone`.
pub fn day_of(at: Timestamp, zone: &TimeZone) -> String {
    at.to_zoned(zone.clone()).date().to_string()
}

impl Spending {
    /// `zone` is the zone of the counting day, from [`crate::config::ServerConfig::spending_zone`].
    pub fn new(config: SpendingConfig, zone: TimeZone, ledger: Arc<dyn SpendingLedger>) -> Self {
        Self {
            config: Arc::new(config),
            zone,
            ledger,
        }
    }

    pub fn config(&self) -> &SpendingConfig {
        &self.config
    }

    pub fn day(&self, at: Timestamp) -> String {
        day_of(at, &self.zone)
    }

    /// Whether a call to `alias` may be made now.
    pub async fn admit(&self, alias: ModelAlias) -> std::result::Result<(), Refusal> {
        self.admit_at(alias, Timestamp::now()).await
    }

    async fn admit_at(&self, alias: ModelAlias, at: Timestamp) -> std::result::Result<(), Refusal> {
        if alias.is_local() {
            return Ok(());
        }
        let Some(limit) = self.config.limit_for(alias.as_str()) else {
            return Ok(());
        };
        let day = self.day(at);
        let refusal = match self.ledger.used_tokens(&day, alias.as_str()).await {
            Ok(used) if used < limit => return Ok(()),
            Ok(used) => Refusal::LimitReached {
                alias: alias.as_str().to_string(),
                used,
                limit,
            },
            Err(error) => {
                tracing::warn!(%error, alias = alias.as_str(), "the day's token count could not be read");
                Refusal::CountUnreadable {
                    alias: alias.as_str().to_string(),
                }
            }
        };
        tracing::warn!(
            alias = alias.as_str(),
            reason = match refusal {
                Refusal::LimitReached { .. } => "limit_reached",
                Refusal::CountUnreadable { .. } => "count_unreadable",
            },
            "a paid model call was refused"
        );
        self.note(&day, alias, ChainOutcome::Refused).await;
        Err(refusal)
    }

    /// Adds a reply to the day's count; a reply is never lost to a failing ledger.
    pub async fn record_reply(&self, alias: ModelAlias, facts: &ReplyFacts) {
        let day = self.day(Timestamp::now());
        let record = UsageRecord {
            day: day.clone(),
            alias: alias.as_str().to_string(),
            model: facts.model.clone(),
            tokens_in: facts.tokens_in,
            tokens_out: facts.tokens_out,
            estimated: facts.estimated,
        };
        if let Err(error) = self.ledger.add_usage(&record).await {
            tracing::warn!(%error, alias = alias.as_str(), "a reply's tokens could not be counted");
        }
        if !alias.is_local() {
            let outcome = if facts.fallbacks >= self.config.exhausted_after_fallbacks {
                ChainOutcome::Degraded
            } else {
                ChainOutcome::Clean
            };
            self.note(&day, alias, outcome).await;
        }
    }

    /// A call that came back as an HTTP failure of the gateway (`status`), or did not reach it
    /// (`None`). Only a 429 or a 5xx says the chain ran out of models.
    pub async fn record_failure(&self, alias: ModelAlias, status: Option<u16>) {
        let ran_out = status.is_some_and(|code| code == 429 || (500..600).contains(&code));
        if alias.is_local() || !ran_out {
            return;
        }
        let day = self.day(Timestamp::now());
        self.note(&day, alias, ChainOutcome::Exhausted).await;
    }

    async fn note(&self, day: &str, alias: ModelAlias, outcome: ChainOutcome) {
        let record = ChainRecord {
            day: day.to_string(),
            alias: alias.as_str().to_string(),
            outcome,
        };
        if let Err(error) = self.ledger.note_chain(&record).await {
            tracing::warn!(%error, alias = alias.as_str(), "the model chain's state could not be noted");
        }
    }
}

#[cfg(test)]
mod tests;

//! `GET /v1/spending` (Q73 item 9): today's model use against the limits, and the state of the
//! free model chain. Counts and aliases only; nothing here names a chat or holds a text.

use jiff::Timestamp;
use serde::{Deserialize, Serialize};

/// Codes of the alerts the spending watch raises (`evt.alert.<level>`). `details.subject` is
/// the alias; `details` carries the numbers.
pub const ALERT_CODE_SPENDING_WARN: &str = "spending_warn";
pub const ALERT_CODE_SPENDING_LIMIT: &str = "spending_limit";
pub const ALERT_CODE_MODELS_EXHAUSTED: &str = "models_exhausted";
pub const ALERT_CODE_MODELS_RECOVERED: &str = "models_recovered";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SpendingStatus {
    /// Not a paid alias: counted, never limited.
    Free,
    /// A paid alias without a limit (absent or zero): counted, never refused.
    Unlimited,
    Ok,
    /// At or past the warning percent of the limit.
    Warning,
    /// At or past the limit: paid calls to the alias are refused until the day changes.
    LimitReached,
}

/// How the chain of models behind a cloud alias is doing today.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChainState {
    Ok,
    /// Some replies came from a model far down the chain.
    Degraded,
    /// The chain gave no answer at least once, and nothing clean has followed.
    Exhausted,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ModelUse {
    /// The model that answered, as LiteLLM reports it; empty when it did not say.
    pub model: String,
    pub calls: i64,
    pub tokens: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AliasSpending {
    pub alias: String,
    pub paid: bool,
    /// The day's token limit; absent when the alias has none.
    pub limit: Option<u64>,
    pub tokens_in: i64,
    pub tokens_out: i64,
    pub calls: i64,
    /// Replies counted by an estimate, and the tokens that came from them.
    pub estimated_calls: i64,
    pub estimated_tokens: i64,
    /// `(tokens_in + tokens_out) / limit` in percent; absent without a limit.
    pub percent: Option<f64>,
    pub status: SpendingStatus,
    /// Calls the guard turned away today.
    pub refused: i64,
    pub models: Vec<ModelUse>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChainFigure {
    pub alias: String,
    pub state: ChainState,
    pub clean: i64,
    pub degraded: i64,
    pub exhausted: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SpendingReport {
    pub at: Timestamp,
    /// The counting day, `YYYY-MM-DD`, in `zone`.
    pub day: String,
    /// `utc`, or the IANA name of the zone whose midnight starts the day.
    pub zone: String,
    pub warn_percent: u8,
    pub aliases: Vec<AliasSpending>,
    pub chains: Vec<ChainFigure>,
}

impl SpendingReport {
    pub fn any_limit_reached(&self) -> bool {
        self.aliases
            .iter()
            .any(|alias| alias.status == SpendingStatus::LimitReached)
    }
}

/// One alias over the last seven counting days, for the weekly report. `days_*` compare each
/// day's tokens with the limit and warning percent in force now.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SpendingWeek {
    pub alias: String,
    pub tokens: i64,
    pub days_warned: u32,
    pub days_at_limit: u32,
    pub refused: i64,
    pub degraded: i64,
    pub exhausted: i64,
}

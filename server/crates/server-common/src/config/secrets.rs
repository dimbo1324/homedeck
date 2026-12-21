//! `[secrets]`: when the owner wants to be reminded that a key expires (Q73 item 15). The
//! values of secrets are never here; only their names and a date.

use std::collections::BTreeMap;

use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use crate::error::{CommonError, Result};

/// The secrets the daily check can tell about: the bot token through the bot's own client,
/// the Telegram session through the collector's status, and every model provider's key through
/// LiteLLM.
pub const SECRET_NAMES: [&str; 6] = [
    "bot_token",
    "telegram_session",
    "gemini_api_key",
    "groq_api_key",
    "openrouter_api_key",
    "mistral_api_key",
];

pub const DEFAULT_WARN_DAYS: u32 = 14;
pub(crate) const MAX_WARN_DAYS: u32 = 365;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SecretsConfig {
    /// How many days ahead of an expiry date the owner is warned.
    pub warn_days: u32,
    /// Optional expiry date (`YYYY-MM-DD`) per secret name.
    pub expires: BTreeMap<String, String>,
}

impl Default for SecretsConfig {
    fn default() -> Self {
        Self {
            warn_days: DEFAULT_WARN_DAYS,
            expires: BTreeMap::new(),
        }
    }
}

impl SecretsConfig {
    pub(super) fn validate(&self) -> Result<()> {
        if !(1..=MAX_WARN_DAYS).contains(&self.warn_days) {
            return Err(CommonError::Config(format!(
                "secrets.warn_days must be between 1 and {MAX_WARN_DAYS}"
            )));
        }
        for (name, date) in &self.expires {
            if !SECRET_NAMES.contains(&name.as_str()) {
                return Err(CommonError::Config(format!(
                    "secrets.expires names `{name}`, which is not one of: {}",
                    SECRET_NAMES.join(", ")
                )));
            }
            if date.parse::<Date>().is_err() {
                return Err(CommonError::Config(format!(
                    "secrets.expires.{name} is not a date (YYYY-MM-DD)"
                )));
            }
        }
        Ok(())
    }

    /// The expiry dates, for the names that have a valid one.
    pub fn expiries(&self) -> BTreeMap<String, Date> {
        self.expires
            .iter()
            .filter_map(|(name, date)| Some((name.clone(), date.parse().ok()?)))
            .collect()
    }
}

#[cfg(test)]
mod tests;

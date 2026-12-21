//! `[spending]`: the daily token limit of the paid model aliases and when the owner is warned
//! (Q73 item 9).

use std::collections::BTreeMap;

use jiff::tz::TimeZone;
use serde::{Deserialize, Serialize};

use crate::error::{CommonError, Result};
use crate::privacy::ModelAlias;

pub const DEFAULT_WARN_PERCENT: u8 = 80;
pub const DEFAULT_EXHAUSTED_AFTER_FALLBACKS: u32 = 2;
pub const DAY_ZONE_UTC: &str = "utc";
pub const DAY_ZONE_OWNER: &str = "owner";

/// What the guard does, and what an absent or zero limit means:
///
/// - an alias not in `paid_aliases` is never limited, only counted;
/// - a paid alias is limited to `limits[alias]`, or to `daily_tokens` without an entry of its
///   own; a limit of `0` (or none at all) means *no limit*: the alias is counted and the
///   owner can see it, but no call is refused.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SpendingConfig {
    /// Cloud aliases that cost money. Empty by default: nothing is refused until the owner
    /// names what is paid.
    pub paid_aliases: Vec<String>,
    /// Tokens (in plus out) a paid alias may use per day when `limits` has no entry for it.
    pub daily_tokens: u64,
    /// Per-alias limits, overriding `daily_tokens`.
    pub limits: BTreeMap<String, u64>,
    /// The share of the limit, in percent, at which the owner is warned (1 to 99).
    pub warn_percent: u8,
    /// A reply that came after at least this many fallbacks of LiteLLM's chain counts as a
    /// worse answer: the free chain is running out.
    pub exhausted_after_fallbacks: u32,
    /// The zone whose midnight starts a new day: `utc` (the day the system's reports key
    /// their figures by), `owner` (`[owner] timezone`) or an IANA name.
    pub day_zone: String,
}

impl Default for SpendingConfig {
    fn default() -> Self {
        Self {
            paid_aliases: Vec::new(),
            daily_tokens: 0,
            limits: BTreeMap::new(),
            warn_percent: DEFAULT_WARN_PERCENT,
            exhausted_after_fallbacks: DEFAULT_EXHAUSTED_AFTER_FALLBACKS,
            day_zone: DAY_ZONE_UTC.to_string(),
        }
    }
}

impl SpendingConfig {
    pub fn is_paid(&self, alias: &str) -> bool {
        self.paid_aliases.iter().any(|paid| paid == alias)
    }

    /// The day's token limit of an alias, or `None` when it has none: not a paid alias, or a
    /// limit of zero.
    pub fn limit_for(&self, alias: &str) -> Option<u64> {
        if !self.is_paid(alias) {
            return None;
        }
        let limit = self.limits.get(alias).copied().unwrap_or(self.daily_tokens);
        (limit > 0).then_some(limit)
    }

    /// The count from which the owner is warned about `limit`.
    pub fn warn_at(&self, limit: u64) -> u64 {
        let scaled = u128::from(limit) * u128::from(self.warn_percent) / 100;
        u64::try_from(scaled).unwrap_or(u64::MAX)
    }

    /// The zone of the counting day. `owner_zone` is what `[owner] timezone` resolved to.
    pub fn zone(&self, owner_zone: &TimeZone) -> TimeZone {
        match self.day_zone.as_str() {
            DAY_ZONE_UTC => TimeZone::UTC,
            DAY_ZONE_OWNER => owner_zone.clone(),
            name => TimeZone::get(name).unwrap_or(TimeZone::UTC),
        }
    }

    pub(super) fn validate(&self) -> Result<()> {
        for alias in self.paid_aliases.iter().chain(self.limits.keys()) {
            match ModelAlias::from_name(alias) {
                None => {
                    return Err(CommonError::Config(format!(
                        "spending: `{alias}` is not a model alias"
                    )));
                }
                Some(known) if known.is_local() => {
                    return Err(CommonError::Config(format!(
                        "spending: `{alias}` is local and is never limited"
                    )));
                }
                Some(_) => {}
            }
        }
        if let Some(alias) = self.limits.keys().find(|alias| !self.is_paid(alias)) {
            return Err(CommonError::Config(format!(
                "spending: a limit is set for `{alias}`, which is not in paid_aliases"
            )));
        }
        if !(1..=99).contains(&self.warn_percent) {
            return Err(CommonError::Config(
                "spending.warn_percent must be between 1 and 99".to_string(),
            ));
        }
        if self.exhausted_after_fallbacks == 0 {
            return Err(CommonError::Config(
                "spending.exhausted_after_fallbacks must be at least 1".to_string(),
            ));
        }
        let name = self.day_zone.as_str();
        if name != DAY_ZONE_UTC && name != DAY_ZONE_OWNER && TimeZone::get(name).is_err() {
            return Err(CommonError::Config(format!(
                "spending.day_zone `{name}` is not `utc`, `owner` or an IANA zone"
            )));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;

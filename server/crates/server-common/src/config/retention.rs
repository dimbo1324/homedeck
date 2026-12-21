//! `[retention]`: how long each kind of data is kept, in one place (Q73 item 13).
//!
//! Everything that deletes only ever does so on a value the owner wrote: the defaults keep
//! what is kept today, and `0` means "for ever" wherever nothing was ever pruned.

use serde::{Deserialize, Serialize};

use crate::error::{CommonError, Result};

pub const DEFAULT_LINK_PAGES_DAYS: u32 = 30;
pub(crate) const MAX_DAYS: u32 = 36_500;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct RetentionConfig {
    /// Database backups kept, the newest first. Absent: `[backup] keep`.
    pub backups: Option<usize>,
    /// Log archives kept; 0 keeps them all. Absent: `[backup] keep_logs`.
    pub log_archives: Option<usize>,
    /// How long a fetched page counts as fresh before the linker fetches it again. The page
    /// itself is never deleted.
    pub link_pages_days: u32,
    /// Transcripts of voice messages older than this are removed from the index (the
    /// recording in the archive stays); 0 keeps them for ever.
    pub transcripts_days: u32,
    /// Daily process figures and storage samples older than this are dropped; 0 keeps them.
    pub figures_days: u32,
    /// Kept morning and weekly reports older than this are dropped; 0 keeps them.
    pub reports_days: u32,
    /// Daily token counts and chain days older than this are dropped; 0 keeps them.
    pub spending_days: u32,
}

impl Default for RetentionConfig {
    fn default() -> Self {
        Self {
            backups: None,
            log_archives: None,
            link_pages_days: DEFAULT_LINK_PAGES_DAYS,
            transcripts_days: 0,
            figures_days: 0,
            reports_days: 0,
            spending_days: 0,
        }
    }
}

impl RetentionConfig {
    pub(super) fn validate(&self) -> Result<()> {
        if self.backups == Some(0) {
            return Err(CommonError::Config(
                "retention.backups must be at least 1".to_string(),
            ));
        }
        for (name, days) in [
            ("link_pages_days", self.link_pages_days),
            ("transcripts_days", self.transcripts_days),
            ("figures_days", self.figures_days),
            ("reports_days", self.reports_days),
            ("spending_days", self.spending_days),
        ] {
            if days > MAX_DAYS {
                return Err(CommonError::Config(format!(
                    "retention.{name} must be at most {MAX_DAYS}"
                )));
            }
        }
        if self.link_pages_days == 0 {
            return Err(CommonError::Config(
                "retention.link_pages_days must be at least 1".to_string(),
            ));
        }
        Ok(())
    }

    /// The days of a kind of data, or `None` when it is kept for ever.
    pub fn days(days: u32) -> Option<u32> {
        (days > 0).then_some(days)
    }
}

#[cfg(test)]
mod tests;

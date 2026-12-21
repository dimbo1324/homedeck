//! `[storage]`: when the disk watch warns (Q72 item 4).

use serde::{Deserialize, Serialize};

use crate::error::{CommonError, Result};

pub(crate) const DEFAULT_WARN_FREE_PERCENT: f64 = 10.0;
pub(crate) const DEFAULT_CRITICAL_FREE_PERCENT: f64 = 5.0;
pub(crate) const MAX_WARN_FREE_PERCENT: f64 = 50.0;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct StorageConfig {
    /// Free space, in percent of a volume, below which the owner gets a warning.
    pub warn_free_percent: f64,
    /// Free space below which the warning is critical.
    pub critical_free_percent: f64,
}

impl Default for StorageConfig {
    fn default() -> Self {
        Self {
            warn_free_percent: DEFAULT_WARN_FREE_PERCENT,
            critical_free_percent: DEFAULT_CRITICAL_FREE_PERCENT,
        }
    }
}

impl StorageConfig {
    pub(super) fn validate(&self) -> Result<()> {
        let warn = self.warn_free_percent;
        let critical = self.critical_free_percent;
        if !(critical > 0.0 && critical < warn && warn <= MAX_WARN_FREE_PERCENT) {
            return Err(CommonError::Config(format!(
                "storage: 0 < critical_free_percent < warn_free_percent <= {MAX_WARN_FREE_PERCENT} must hold"
            )));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;

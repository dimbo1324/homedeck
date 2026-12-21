//! When the disk watch speaks: a pure decision per volume, from its free percent and what was
//! last said about it.

use serde::{Deserialize, Serialize};
use server_common::config::StorageConfig;

/// A warning is not repeated until the volume recovered by this many points...
pub(crate) const HYSTERESIS_POINTS: f64 = 2.0;
/// ...or this long has passed.
pub(crate) const REPEAT_AFTER_S: i64 = 24 * 3600;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Level {
    Warning,
    Critical,
}

/// What was last said about a volume, kept between runs.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub(crate) struct Memory {
    pub(crate) level: Level,
    /// Epoch seconds of the last alert, or of the moment another alert covered the volume.
    pub(crate) at: i64,
    pub(crate) free_percent: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Decision {
    Silent,
    Raise(Level),
    /// The volume improved from critical to warning: remember the lower level, say nothing.
    Remember(Level),
    /// The volume recovered: forget it, so the next fall is a new warning.
    Clear,
}

pub(crate) fn level_of(config: &StorageConfig, free_percent: f64) -> Option<Level> {
    if free_percent < config.critical_free_percent {
        Some(Level::Critical)
    } else if free_percent < config.warn_free_percent {
        Some(Level::Warning)
    } else {
        None
    }
}

pub(crate) fn decide(
    config: &StorageConfig,
    free_percent: f64,
    memory: Option<&Memory>,
    now_s: i64,
) -> Decision {
    let now_level = level_of(config, free_percent);
    match (memory, now_level) {
        (None, None) => Decision::Silent,
        (None, Some(level)) => Decision::Raise(level),
        (Some(_), None) => {
            if free_percent >= config.warn_free_percent + HYSTERESIS_POINTS {
                Decision::Clear
            } else {
                Decision::Silent
            }
        }
        (Some(last), Some(level)) => {
            if last.level == Level::Warning && level == Level::Critical {
                return Decision::Raise(Level::Critical);
            }
            if now_s.saturating_sub(last.at) >= REPEAT_AFTER_S {
                return Decision::Raise(level);
            }
            let improved = last.level == Level::Critical
                && level == Level::Warning
                && free_percent >= config.critical_free_percent + HYSTERESIS_POINTS;
            if improved {
                Decision::Remember(Level::Warning)
            } else {
                Decision::Silent
            }
        }
    }
}

#[cfg(test)]
mod tests;

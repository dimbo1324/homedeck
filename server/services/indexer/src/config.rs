//! Indexer settings from the environment.

use std::time::Duration;

use anyhow::bail;

const DEFAULT_POLL_SECONDS: u64 = 15;
const DEFAULT_SWEEP_SECONDS: u64 = 300;
const DEFAULT_BATCH_RECORDS: usize = 500;
const DEFAULT_PUBLISH_CONCURRENCY: usize = 32;

#[derive(Debug, Clone)]
pub(crate) struct Config {
    /// How often the archive is looked at (`INDEXER_POLL_SECONDS`).
    pub(crate) poll: Duration,
    /// How often every chat is looked at even when its `state.json` did not change
    /// (`INDEXER_SWEEP_SECONDS`): a part appended to without a state update is still found.
    pub(crate) sweep: Duration,
    /// Lines per batch: one transaction, one round of events, one progress write
    /// (`INDEXER_BATCH_RECORDS`).
    pub(crate) batch_records: usize,
    pub(crate) publish_concurrency: usize,
}

fn number<T: std::str::FromStr>(name: &str, default: T) -> anyhow::Result<T> {
    match std::env::var(name) {
        Ok(value) if !value.trim().is_empty() => value
            .trim()
            .parse()
            .map_err(|_| anyhow::anyhow!("{name} is not a valid number")),
        _ => Ok(default),
    }
}

impl Config {
    pub(crate) fn from_env() -> anyhow::Result<Self> {
        let poll: u64 = number("INDEXER_POLL_SECONDS", DEFAULT_POLL_SECONDS)?;
        let sweep: u64 = number("INDEXER_SWEEP_SECONDS", DEFAULT_SWEEP_SECONDS)?;
        let batch_records: usize = number("INDEXER_BATCH_RECORDS", DEFAULT_BATCH_RECORDS)?;
        if poll == 0 {
            bail!("INDEXER_POLL_SECONDS must be at least 1");
        }
        if !(10..=5000).contains(&batch_records) {
            bail!("INDEXER_BATCH_RECORDS must be between 10 and 5000");
        }
        Ok(Self {
            poll: Duration::from_secs(poll),
            sweep: Duration::from_secs(sweep.max(poll)),
            batch_records,
            publish_concurrency: DEFAULT_PUBLISH_CONCURRENCY,
        })
    }
}

#[cfg(test)]
mod tests;

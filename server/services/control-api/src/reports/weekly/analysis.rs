//! The weekly report's arithmetic on the daily figures: this week (the last seven UTC days)
//! against the previous four. Pure: the caller loads the rows and the samples.

use std::collections::{BTreeMap, BTreeSet};

use server_common::api::{FailureStat, ModelWeek, NameCount, ProcessSpeed, UsageRanking};

use crate::reports::figures::{Key, Sums, label_value};

const MIN_RUNS_THIS: i64 = 5;
const MIN_RUNS_COMPARED: i64 = 10;
const SLOWER_RATIO: f64 = 1.5;
const SLOWER_MIN_DELTA_MS: u64 = 100;
const MIN_FAILURES: i64 = 2;
pub(crate) const TOP: usize = 8;

pub(crate) struct Input<'a> {
    pub(crate) figures: &'a [(Key, Sums)],
    /// The first UTC day of this week, `YYYY-MM-DD`.
    pub(crate) week_start: &'a str,
    /// The first UTC day of the four weeks before it.
    pub(crate) history_start: &'a str,
    pub(crate) enough_history: bool,
    /// Ids of the presets in the catalog, when there is one to read.
    pub(crate) preset_catalog: Option<&'a [String]>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Period {
    This,
    Previous,
}

impl Input<'_> {
    fn period(&self, key: &Key) -> Option<Period> {
        if key.day.as_str() >= self.week_start {
            Some(Period::This)
        } else if key.day.as_str() >= self.history_start {
            Some(Period::Previous)
        } else {
            None
        }
    }
}

#[derive(Default)]
struct Pair {
    this: Sums,
    previous: Sums,
}

impl Pair {
    fn add(&mut self, period: Period, sums: &Sums) {
        match period {
            Period::This => self.this.add(sums),
            Period::Previous => self.previous.add(sums),
        }
    }
}

pub(crate) struct Speeds {
    pub(crate) slowest: Vec<ProcessSpeed>,
    pub(crate) slower: Vec<ProcessSpeed>,
}

pub(crate) fn speeds(input: &Input<'_>) -> Speeds {
    let mut groups: BTreeMap<(String, String), Pair> = BTreeMap::new();
    for (key, sums) in input.figures {
        if key.outcome != "ok" {
            continue;
        }
        let Some(period) = input.period(key) else {
            continue;
        };
        groups
            .entry((key.process.clone(), key.label.clone()))
            .or_default()
            .add(period, sums);
    }
    let mut all: Vec<ProcessSpeed> = groups
        .into_iter()
        .filter(|(_, pair)| pair.this.count >= MIN_RUNS_THIS)
        .map(|((process, label), pair)| {
            let p95 = pair.this.percentile_ms(0.95);
            let previous = (pair.previous.count >= MIN_RUNS_COMPARED)
                .then(|| pair.previous.percentile_ms(0.95))
                .filter(|previous| *previous > 0);
            ProcessSpeed {
                process,
                label,
                runs: pair.this.count,
                p50_ms: pair.this.percentile_ms(0.5),
                p95_ms: p95,
                previous_p95_ms: previous,
                ratio: previous.map(|previous| p95 as f64 / previous as f64),
            }
        })
        .collect();
    let mut slower: Vec<ProcessSpeed> = all
        .iter()
        .filter(|speed| {
            speed.runs >= MIN_RUNS_COMPARED
                && speed.ratio.is_some_and(|ratio| ratio >= SLOWER_RATIO)
                && speed.previous_p95_ms.is_some_and(|previous| {
                    speed.p95_ms.saturating_sub(previous) >= SLOWER_MIN_DELTA_MS
                })
        })
        .cloned()
        .collect();
    slower.sort_by(|a, b| {
        b.ratio
            .partial_cmp(&a.ratio)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a.process.cmp(&b.process))
    });
    slower.truncate(TOP);
    all.sort_by(|a, b| {
        b.p95_ms
            .cmp(&a.p95_ms)
            .then_with(|| a.process.cmp(&b.process))
            .then_with(|| a.label.cmp(&b.label))
    });
    all.truncate(TOP);
    Speeds {
        slowest: all,
        slower,
    }
}

pub(crate) struct Failures {
    pub(crate) frequent: Vec<FailureStat>,
    pub(crate) new: Vec<FailureStat>,
}

pub(crate) fn failures(input: &Input<'_>) -> Failures {
    let mut runs: BTreeMap<String, i64> = BTreeMap::new();
    let mut failed_now: BTreeMap<(String, String), i64> = BTreeMap::new();
    let mut failed_before: BTreeSet<(String, String)> = BTreeSet::new();
    for (key, sums) in input.figures {
        let Some(period) = input.period(key) else {
            continue;
        };
        let error = label_value(&key.label, "error")
            .unwrap_or_default()
            .to_string();
        match period {
            Period::This => {
                if key.outcome != "skipped" {
                    *runs.entry(key.process.clone()).or_default() += sums.count;
                }
                if key.outcome == "failed" {
                    *failed_now.entry((key.process.clone(), error)).or_default() += sums.count;
                }
            }
            Period::Previous => {
                if key.outcome == "failed" {
                    failed_before.insert((key.process.clone(), error));
                }
            }
        }
    }
    let stat = |process: &str, error: &str, count: i64| {
        let total = runs.get(process).copied().unwrap_or(count).max(1);
        FailureStat {
            process: process.to_string(),
            error: error.to_string(),
            count,
            runs: total,
            percent: count as f64 * 100.0 / total as f64,
        }
    };
    let mut frequent: Vec<FailureStat> = failed_now
        .iter()
        .filter(|(_, count)| **count >= MIN_FAILURES)
        .map(|((process, error), count)| stat(process, error, *count))
        .collect();
    frequent.sort_by(|a, b| {
        b.count
            .cmp(&a.count)
            .then_with(|| a.process.cmp(&b.process))
            .then_with(|| a.error.cmp(&b.error))
    });
    let new: Vec<FailureStat> = if input.enough_history {
        frequent
            .iter()
            .filter(|failure| {
                !failed_before.contains(&(failure.process.clone(), failure.error.clone()))
            })
            .take(TOP)
            .cloned()
            .collect()
    } else {
        Vec::new()
    };
    frequent.truncate(TOP);
    Failures { frequent, new }
}

fn ranking(
    input: &Input<'_>,
    pick: impl Fn(&Key) -> Option<String>,
    catalog: Option<&[String]>,
) -> UsageRanking {
    let mut now: BTreeMap<String, i64> = BTreeMap::new();
    let mut before: BTreeSet<String> = BTreeSet::new();
    for (key, sums) in input.figures {
        let (Some(period), Some(name)) = (input.period(key), pick(key)) else {
            continue;
        };
        match period {
            Period::This => *now.entry(name).or_default() += sums.count,
            Period::Previous => {
                before.insert(name);
            }
        }
    }
    let idle = before
        .iter()
        .filter(|name| !now.contains_key(*name))
        .cloned()
        .collect();
    let never = catalog
        .map(|names| {
            names
                .iter()
                .filter(|name| !now.contains_key(*name) && !before.contains(*name))
                .cloned()
                .collect()
        })
        .unwrap_or_default();
    let mut most: Vec<NameCount> = now
        .into_iter()
        .map(|(name, count)| NameCount { name, count })
        .collect();
    most.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.name.cmp(&b.name)));
    most.truncate(TOP);
    UsageRanking { most, never, idle }
}

pub(crate) fn tools(input: &Input<'_>) -> UsageRanking {
    ranking(
        input,
        |key| {
            (key.process == "tools.call")
                .then(|| label_value(&key.label, "tool").map(str::to_string))
                .flatten()
        },
        None,
    )
}

pub(crate) fn commands(input: &Input<'_>) -> UsageRanking {
    ranking(
        input,
        |key| {
            if key.process != "bot.command" {
                return None;
            }
            let kind = label_value(&key.label, "kind")?;
            if kind != "command" && kind != "button" {
                return None;
            }
            label_value(&key.label, "name").map(str::to_string)
        },
        None,
    )
}

pub(crate) fn presets(input: &Input<'_>) -> UsageRanking {
    ranking(
        input,
        |key| {
            (key.process == "bot.command")
                .then(|| label_value(&key.label, "preset").map(str::to_string))
                .flatten()
        },
        input.preset_catalog,
    )
}

#[derive(Default)]
struct ModelTally {
    calls: i64,
    failed: i64,
    ok: Sums,
    by_model: BTreeMap<String, i64>,
    tokens_in: i64,
    tokens_out: i64,
    previous_tokens: i64,
}

pub(crate) fn models(input: &Input<'_>) -> Vec<ModelWeek> {
    let mut tallies: BTreeMap<String, ModelTally> = BTreeMap::new();
    for (key, sums) in input.figures {
        if key.process != "llm.chat" {
            continue;
        }
        let (Some(period), Some(alias)) = (input.period(key), label_value(&key.label, "alias"))
        else {
            continue;
        };
        let tally = tallies.entry(alias.to_string()).or_default();
        match period {
            Period::Previous => {
                tally.previous_tokens = tally
                    .previous_tokens
                    .saturating_add(sums.tokens_in.saturating_add(sums.tokens_out));
            }
            Period::This => {
                tally.calls += sums.count;
                tally.tokens_in = tally.tokens_in.saturating_add(sums.tokens_in);
                tally.tokens_out = tally.tokens_out.saturating_add(sums.tokens_out);
                match key.outcome.as_str() {
                    "failed" => tally.failed += sums.count,
                    "ok" => {
                        tally.ok.add(sums);
                        if let Some(model) = label_value(&key.label, "model") {
                            *tally.by_model.entry(model.to_string()).or_default() += sums.count;
                        }
                    }
                    _ => {}
                }
            }
        }
    }
    let mut weeks: Vec<ModelWeek> = tallies
        .into_iter()
        .filter(|(_, tally)| tally.calls > 0)
        .map(|(alias, tally)| {
            let usual = tally.by_model.values().copied().max().unwrap_or(0);
            let answered: i64 = tally.by_model.values().sum();
            ModelWeek {
                alias,
                calls: tally.calls,
                failed: tally.failed,
                fallbacks: answered - usual,
                tokens_in: tally.tokens_in,
                tokens_out: tally.tokens_out,
                p50_ms: tally.ok.percentile_ms(0.5),
                p95_ms: tally.ok.percentile_ms(0.95),
                previous_tokens: (tally.previous_tokens > 0).then_some(tally.previous_tokens / 4),
            }
        })
        .collect();
    weeks.sort_by(|a, b| {
        (b.tokens_in + b.tokens_out)
            .cmp(&(a.tokens_in + a.tokens_out))
            .then_with(|| a.alias.cmp(&b.alias))
    });
    weeks
}

#[cfg(test)]
mod tests;

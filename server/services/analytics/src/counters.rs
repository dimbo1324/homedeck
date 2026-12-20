//! The streaming counters of the day in progress (spec §6.8). Messages are counted into
//! per-(day, chat) deltas held in memory; [`crate::flush::Flusher`] merges a delta into the
//! stored sketches and empties it, so memory is bounded by what arrives between two flushes.

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, PoisonError};

use jiff::Timestamp;
use jiff::civil::Date;
use knowledge_core::terms;

use crate::calendar;
use crate::sketch::{CountMin, HyperLogLog, SketchError, TopK};

/// More live (day, chat) deltas than this makes the next handler flush at once: a backfill
/// across many years must not hold a delta per day until the timer fires.
pub const MAX_LIVE_DELTAS: usize = 512;

#[derive(Debug, Clone)]
pub struct DayDelta {
    pub cms: CountMin,
    pub top: TopK,
    pub authors: HyperLogLog,
    pub messages: u64,
    pub replies: u64,
    pub views: i64,
    pub forwards: i64,
    pub reactions: i64,
}

impl DayDelta {
    fn new() -> Self {
        Self {
            cms: CountMin::new(),
            top: TopK::new(),
            authors: HyperLogLog::new(),
            messages: 0,
            replies: 0,
            views: 0,
            forwards: 0,
            reactions: 0,
        }
    }

    pub fn merge(&mut self, other: &Self) -> Result<(), SketchError> {
        self.cms.merge(&other.cms)?;
        self.top.merge(&other.top);
        self.authors.merge(&other.authors);
        self.messages += other.messages;
        self.replies += other.replies;
        self.views += other.views;
        self.forwards += other.forwards;
        self.reactions += other.reactions;
        Ok(())
    }
}

pub struct Observation<'a> {
    pub chat_id: i64,
    pub at: Timestamp,
    pub text: Option<&'a str>,
    pub sender_id: Option<i64>,
    pub is_reply: bool,
    pub views: i64,
    pub forwards: i64,
    pub reactions: i64,
}

#[derive(Default)]
pub struct Counters {
    days: Mutex<HashMap<(Date, i64), DayDelta>>,
}

impl Counters {
    fn guard(&self) -> MutexGuard<'_, HashMap<(Date, i64), DayDelta>> {
        self.days.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn observe(&self, observation: &Observation<'_>) {
        let terms = observation.text.map(terms::terms).unwrap_or_default();
        let key = (calendar::utc_day(observation.at), observation.chat_id);
        let mut days = self.guard();
        let delta = days.entry(key).or_insert_with(DayDelta::new);
        delta.messages += 1;
        delta.replies += u64::from(observation.is_reply);
        delta.views += observation.views;
        delta.forwards += observation.forwards;
        delta.reactions += observation.reactions;
        if let Some(sender) = observation.sender_id {
            delta.authors.add_i64(sender);
        }
        for term in &terms {
            delta.cms.add(term.as_bytes(), 1);
            delta.top.add(term, 1);
        }
    }

    pub fn live(&self) -> usize {
        self.guard().len()
    }

    /// Hands every delta over and leaves the counters empty.
    pub fn take_all(&self) -> Vec<((Date, i64), DayDelta)> {
        std::mem::take(&mut *self.guard()).into_iter().collect()
    }

    /// Puts back a delta whose write failed, merged with whatever arrived meanwhile.
    pub fn restore(&self, key: (Date, i64), delta: DayDelta) {
        let mut days = self.guard();
        match days.get_mut(&key) {
            Some(newer) => {
                if let Err(error) = newer.merge(&delta) {
                    tracing::error!(chat_id = key.1, %error, "a delta could not be merged back; its counts are lost");
                }
            }
            None => {
                days.insert(key, delta);
            }
        }
    }
}

#[cfg(test)]
mod tests;

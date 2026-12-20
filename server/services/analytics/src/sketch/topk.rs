//! Space-Saving (Metwally et al.) with K = 1000 slots: when the summary is full, a new term
//! takes over the slot of the smallest one and inherits its count as its error bound. Any
//! term with a true count above N/K is certain to be present; reported counts never fall
//! below the truth. Summaries merge with the mergeable-summaries rule (Agarwal et al.).

use std::collections::{BTreeSet, HashMap};

use super::SketchError;
use super::codec::{Reader, put_varint};

pub const CAPACITY: usize = 1000;
const MAX_TERM_BYTES: usize = 256;
const MAGIC: &[u8; 4] = b"HDTK";
const VERSION: u8 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Slot {
    count: u64,
    error: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Counted {
    pub term: String,
    pub count: u64,
    /// The count may exceed the truth by at most this much.
    pub error: u64,
}

#[derive(Debug, Clone)]
pub struct TopK {
    capacity: usize,
    slots: HashMap<String, Slot>,
    order: BTreeSet<(u64, String)>,
}

impl Default for TopK {
    fn default() -> Self {
        Self::new()
    }
}

impl TopK {
    pub fn new() -> Self {
        Self::with_capacity(CAPACITY)
    }

    pub fn with_capacity(capacity: usize) -> Self {
        Self {
            capacity: capacity.max(1),
            slots: HashMap::new(),
            order: BTreeSet::new(),
        }
    }

    pub fn len(&self) -> usize {
        self.slots.len()
    }

    pub fn is_empty(&self) -> bool {
        self.slots.is_empty()
    }

    pub fn add(&mut self, term: &str, by: u64) {
        if by == 0 || term.is_empty() || term.len() > MAX_TERM_BYTES {
            return;
        }
        if let Some(slot) = self.slots.get_mut(term) {
            self.order.remove(&(slot.count, term.to_string()));
            slot.count = slot.count.saturating_add(by);
            self.order.insert((slot.count, term.to_string()));
            return;
        }
        let slot = if self.slots.len() < self.capacity {
            Slot {
                count: by,
                error: 0,
            }
        } else {
            let Some((smallest, evicted)) = self.order.pop_first() else {
                return;
            };
            self.slots.remove(&evicted);
            Slot {
                count: smallest.saturating_add(by),
                error: smallest,
            }
        };
        self.order.insert((slot.count, term.to_string()));
        self.slots.insert(term.to_string(), slot);
    }

    /// The count a term missing from a full summary may have had without being tracked.
    fn floor(&self) -> u64 {
        if self.slots.len() >= self.capacity {
            self.order.first().map_or(0, |(count, _)| *count)
        } else {
            0
        }
    }

    pub fn merge(&mut self, other: &Self) {
        let (floor_self, floor_other) = (self.floor(), other.floor());
        let mut combined: HashMap<String, Slot> =
            HashMap::with_capacity(self.slots.len() + other.slots.len());
        for (term, mine) in &self.slots {
            let theirs = other.slots.get(term).copied().unwrap_or(Slot {
                count: floor_other,
                error: floor_other,
            });
            combined.insert(
                term.clone(),
                Slot {
                    count: mine.count.saturating_add(theirs.count),
                    error: mine.error.saturating_add(theirs.error),
                },
            );
        }
        for (term, theirs) in &other.slots {
            if self.slots.contains_key(term) {
                continue;
            }
            combined.insert(
                term.clone(),
                Slot {
                    count: theirs.count.saturating_add(floor_self),
                    error: theirs.error.saturating_add(floor_self),
                },
            );
        }
        self.capacity = self.capacity.max(other.capacity);
        self.rebuild(combined);
    }

    fn rebuild(&mut self, combined: HashMap<String, Slot>) {
        let mut ranked: Vec<(String, Slot)> = combined.into_iter().collect();
        ranked.sort_by(|a, b| b.1.count.cmp(&a.1.count).then_with(|| a.0.cmp(&b.0)));
        ranked.truncate(self.capacity);
        self.slots.clear();
        self.order.clear();
        for (term, slot) in ranked {
            self.order.insert((slot.count, term.clone()));
            self.slots.insert(term, slot);
        }
    }

    /// Every tracked term, the most frequent first.
    pub fn top(&self) -> Vec<Counted> {
        let mut out: Vec<Counted> = self
            .slots
            .iter()
            .map(|(term, slot)| Counted {
                term: term.clone(),
                count: slot.count,
                error: slot.error,
            })
            .collect();
        out.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.term.cmp(&b.term)));
        out
    }

    pub fn encode(&self) -> Vec<u8> {
        let top = self.top();
        let mut out = Vec::with_capacity(16 + top.len() * 24);
        out.extend_from_slice(MAGIC);
        out.push(VERSION);
        put_varint(&mut out, self.capacity as u64);
        put_varint(&mut out, top.len() as u64);
        for entry in &top {
            put_varint(&mut out, entry.term.len() as u64);
            out.extend_from_slice(entry.term.as_bytes());
            put_varint(&mut out, entry.count);
            put_varint(&mut out, entry.error);
        }
        out
    }

    pub fn decode(bytes: &[u8]) -> Result<Self, SketchError> {
        let mut reader = Reader::new(bytes);
        reader.expect_header(MAGIC, "top-k", VERSION)?;
        let capacity = reader.varint_usize()?;
        let count = reader.varint_usize()?;
        if capacity == 0 || capacity > 1_000_000 || count > capacity {
            return Err(SketchError::Malformed("a top-k size out of range"));
        }
        let mut summary = Self::with_capacity(capacity);
        for _ in 0..count {
            let length = reader.varint_usize()?;
            let term = String::from_utf8(reader.take(length)?.to_vec())
                .map_err(|_| SketchError::Malformed("a term that is not UTF-8"))?;
            let slot = Slot {
                count: reader.varint()?,
                error: reader.varint()?,
            };
            summary.order.insert((slot.count, term.clone()));
            summary.slots.insert(term, slot);
        }
        Ok(summary)
    }
}

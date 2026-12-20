//! Reciprocal Rank Fusion: each list gives a message `1 / (k + rank)`, and a message in
//! several lists adds them up. Ranks start at 1; only the order of a list matters, so lists
//! with incomparable scores (a rank, a similarity, a distance) can be merged.

use std::collections::HashMap;

use jiff::Timestamp;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) struct MsgKey {
    pub chat_id: i64,
    pub msg_id: i64,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct Candidate {
    pub key: MsgKey,
    pub date: Timestamp,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct Fused {
    pub key: MsgKey,
    pub date: Timestamp,
    pub score: f64,
}

pub(crate) fn rrf(lists: &[&[Candidate]], k: f64) -> Vec<Fused> {
    let mut merged: HashMap<MsgKey, Fused> = HashMap::new();
    for list in lists {
        for (index, candidate) in list.iter().enumerate() {
            let contribution = 1.0 / (k + (index + 1) as f64);
            merged
                .entry(candidate.key)
                .and_modify(|fused| fused.score += contribution)
                .or_insert(Fused {
                    key: candidate.key,
                    date: candidate.date,
                    score: contribution,
                });
        }
    }
    let mut out: Vec<Fused> = merged.into_values().collect();
    out.sort_by(|a, b| {
        b.score
            .total_cmp(&a.score)
            .then_with(|| b.date.cmp(&a.date))
            .then_with(|| a.key.cmp(&b.key))
    });
    out
}

#[cfg(test)]
mod tests;

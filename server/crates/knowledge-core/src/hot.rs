//! How hot a candidate is (spec §6.8), and how a digest's items are kept diverse.
//!
//! ```text
//! score = w1·ln(1+msgs) + w2·ln(1+authors) + w3·ln(1+replies)
//!       + w4·ln(1+views)/10 + w5·ln(1+forwards) + w6·ln(1+reactions)
//!       + w7·spread(chats) + w8·max(0, z_trend) + w9·relevance − penalties
//! ```
//!
//! A trend is a deviation from the chat's own norm: "bank" in a banking chat is not hot
//! every week. Pure functions, shared by analytics (which stores `hot_items`) and the
//! digest builder (which ranks them).

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct Features {
    pub msgs: f64,
    pub authors: f64,
    pub replies: f64,
    pub views: f64,
    pub forwards: f64,
    pub reactions: f64,
    /// Distinct chats the candidate appears in.
    pub chats: f64,
    pub z_trend: f64,
    /// Best relevance to the interests profile, 0..1.
    pub relevance: f64,
    pub spam: bool,
    pub service: bool,
    pub stickers_only: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Weights {
    pub msgs: f64,
    pub authors: f64,
    pub replies: f64,
    pub views: f64,
    pub forwards: f64,
    pub reactions: f64,
    pub spread: f64,
    pub trend: f64,
    pub relevance: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Penalties {
    pub spam: f64,
    pub service: f64,
    pub stickers_only: f64,
}

/// Spreading to more chats counts, with diminishing returns; one chat is no spread.
pub fn spread(chats: f64) -> f64 {
    if chats <= 1.0 { 0.0 } else { chats.ln() }
}

pub fn score(f: &Features, w: &Weights, p: &Penalties) -> f64 {
    let ln1p = |x: f64| x.max(0.0).ln_1p();
    let mut total = w.msgs * ln1p(f.msgs)
        + w.authors * ln1p(f.authors)
        + w.replies * ln1p(f.replies)
        + w.views * ln1p(f.views) / 10.0
        + w.forwards * ln1p(f.forwards)
        + w.reactions * ln1p(f.reactions)
        + w.spread * spread(f.chats)
        + w.trend * f.z_trend.max(0.0)
        + w.relevance * f.relevance.clamp(0.0, 1.0);
    if f.spam {
        total -= p.spam;
    }
    if f.service {
        total -= p.service;
    }
    if f.stickers_only {
        total -= p.stickers_only;
    }
    total
}

/// The feature vector in the weights' order, for fitting weights from feedback.
pub fn feature_vector(f: &Features) -> [f64; 9] {
    let ln1p = |x: f64| x.max(0.0).ln_1p();
    [
        ln1p(f.msgs),
        ln1p(f.authors),
        ln1p(f.replies),
        ln1p(f.views) / 10.0,
        ln1p(f.forwards),
        ln1p(f.reactions),
        spread(f.chats),
        f.z_trend.max(0.0),
        f.relevance.clamp(0.0, 1.0),
    ]
}

/// `z = (current − mean) / (std + 1)` over the previous periods (spec §6.8). With no
/// history there is no norm to deviate from, so the trend is 0.
pub fn z_score(current: f64, history: &[f64]) -> f64 {
    if history.is_empty() {
        return 0.0;
    }
    let n = history.len() as f64;
    let mean = history.iter().sum::<f64>() / n;
    let variance = history.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / n;
    (current - mean) / (variance.sqrt() + 1.0)
}

/// A candidate for MMR selection.
pub struct MmrCandidate<'a> {
    pub score: f64,
    /// Unit-length or not; cosine is computed. `None`: no embedding, never "similar".
    pub embedding: Option<&'a [f32]>,
    pub chat_ids: &'a [i64],
}

/// Maximal Marginal Relevance (spec §6.8): picks up to `top_n` candidates, each maximising
/// `λ·relevance − (1−λ)·max similarity to those already picked`, never taking more than
/// `max_per_chat` from one chat. Scores are min-max normalised first so λ means the same
/// whatever the score scale. Returns indices into `candidates`, in pick order.
pub fn mmr(
    candidates: &[MmrCandidate<'_>],
    lambda: f64,
    top_n: usize,
    max_per_chat: usize,
) -> Vec<usize> {
    let (min, max) = candidates
        .iter()
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), c| {
            (lo.min(c.score), hi.max(c.score))
        });
    let range = if max > min { max - min } else { 1.0 };
    let relevance: Vec<f64> = candidates.iter().map(|c| (c.score - min) / range).collect();

    let mut picked: Vec<usize> = Vec::new();
    let mut per_chat: std::collections::HashMap<i64, usize> = std::collections::HashMap::new();
    while picked.len() < top_n {
        let mut best: Option<(usize, f64)> = None;
        for (index, candidate) in candidates.iter().enumerate() {
            if picked.contains(&index) {
                continue;
            }
            let over_quota = candidate
                .chat_ids
                .iter()
                .any(|chat| per_chat.get(chat).copied().unwrap_or(0) >= max_per_chat);
            if over_quota {
                continue;
            }
            let similarity = picked
                .iter()
                .filter_map(|&other| {
                    Some(cosine(candidate.embedding?, candidates[other].embedding?))
                })
                .fold(0.0f64, f64::max);
            let value = lambda * relevance[index] - (1.0 - lambda) * similarity;
            if best.is_none_or(|(_, best_value)| value > best_value) {
                best = Some((index, value));
            }
        }
        let Some((index, _)) = best else { break };
        for chat in candidates[index].chat_ids {
            *per_chat.entry(*chat).or_insert(0) += 1;
        }
        picked.push(index);
    }
    picked
}

fn cosine(a: &[f32], b: &[f32]) -> f64 {
    let (mut dot, mut na, mut nb) = (0.0f64, 0.0f64, 0.0f64);
    for (x, y) in a.iter().zip(b) {
        let (x, y) = (f64::from(*x), f64::from(*y));
        dot += x * y;
        na += x * x;
        nb += y * y;
    }
    if na == 0.0 || nb == 0.0 {
        0.0
    } else {
        dot / (na.sqrt() * nb.sqrt())
    }
}

#[cfg(test)]
mod tests;

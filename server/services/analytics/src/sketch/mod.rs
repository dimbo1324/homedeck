//! Fixed-memory counters (spec §6.8): a Count-Min Sketch for term frequencies, a
//! Space-Saving summary for the top terms and a HyperLogLog for distinct authors. Each has a
//! `merge`, so the counts of one chat-day can be written in pieces, and a compact binary form
//! for the `sketches` table.

mod codec;
pub mod cms;
pub mod hll;
pub mod topk;

use std::hash::Hasher;

pub use cms::CountMin;
pub use hll::HyperLogLog;
pub use topk::TopK;
use twox_hash::XxHash64;

#[derive(Debug, thiserror::Error)]
pub enum SketchError {
    #[error("the sketch bytes end too early")]
    Truncated,
    #[error("the bytes are not a {0} sketch")]
    BadMagic(&'static str),
    #[error("unsupported sketch version {0}")]
    Version(u8),
    #[error("sketch shapes differ: {0}")]
    Shape(String),
    #[error("the sketch is malformed: {0}")]
    Malformed(&'static str),
}

pub(crate) fn hash64(seed: u64, bytes: &[u8]) -> u64 {
    let mut hasher = XxHash64::with_seed(seed);
    hasher.write(bytes);
    hasher.finish()
}

#[cfg(test)]
mod tests;

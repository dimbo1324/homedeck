//! SimHash for near copies (spec §6.8): a repost with an edited line keeps most of its
//! shingles, so its 64-bit fingerprint differs from the original in few bits. Two texts are
//! near copies at Hamming distance ≤ [`MAX_DISTANCE`].
//!
//! Lookup without a scan: split the fingerprint into four 16-bit bands. Two fingerprints
//! within distance 3 differ in at most three bands, so they agree exactly on at least one
//! (pigeonhole); candidates come from equality on `(band, value)`, then the full distance is
//! checked.

use std::hash::Hasher;

use twox_hash::XxHash64;

pub const MAX_DISTANCE: u32 = 3;
pub const BANDS: usize = 4;
/// Shingles of this many words; texts shorter than one shingle get no fingerprint.
const SHINGLE_WORDS: usize = 3;
/// A text with fewer words than this is too short to tell a copy from a coincidence.
const MIN_WORDS: usize = 8;
const SEED: u64 = 0x5eed_0f51_7a5e;

/// The fingerprint of a text, from its search key; `None` for a text too short.
pub fn simhash64(text: &str) -> Option<i64> {
    let key = crate::text::search_key(text);
    let words: Vec<&str> = key
        .split_whitespace()
        .filter(|token| !crate::urls::looks_like_url(token))
        .flat_map(|token| token.split(|c: char| !c.is_alphanumeric()))
        .filter(|word| !word.is_empty())
        .map(|word| {
            if word.chars().all(|c| c.is_ascii_digit()) {
                "0"
            } else {
                word
            }
        })
        .collect();
    if words.len() < MIN_WORDS {
        return None;
    }
    let mut weights = [0i32; 64];
    for shingle in words.windows(SHINGLE_WORDS) {
        let mut hasher = XxHash64::with_seed(SEED);
        for word in shingle {
            hasher.write(word.as_bytes());
            hasher.write_u8(0x1f);
        }
        let hash = hasher.finish();
        for (bit, weight) in weights.iter_mut().enumerate() {
            if hash >> bit & 1 == 1 {
                *weight += 1;
            } else {
                *weight -= 1;
            }
        }
    }
    let mut fingerprint = 0u64;
    for (bit, weight) in weights.iter().enumerate() {
        if *weight > 0 {
            fingerprint |= 1 << bit;
        }
    }
    Some(i64::from_ne_bytes(fingerprint.to_ne_bytes()))
}

/// The four 16-bit bands of a fingerprint, as stored in `simhash_bands.value`.
pub fn bands(fingerprint: i64) -> [i32; BANDS] {
    let bits = u64::from_ne_bytes(fingerprint.to_ne_bytes());
    let mut out = [0i32; BANDS];
    for (index, band) in out.iter_mut().enumerate() {
        *band = i32::from(((bits >> (index * 16)) & 0xffff) as u16);
    }
    out
}

pub fn hamming(a: i64, b: i64) -> u32 {
    (a ^ b).count_ones()
}

pub fn is_near_copy(a: i64, b: i64) -> bool {
    hamming(a, b) <= MAX_DISTANCE
}

#[cfg(test)]
mod tests;

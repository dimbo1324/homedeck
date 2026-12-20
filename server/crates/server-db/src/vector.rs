//! Vectors: `halfvec(1024)` in the database, `Vec<f32>` everywhere else.

use pgvector::HalfVector;

pub const DIM: usize = 1024;

pub fn to_half(values: &[f32]) -> crate::Result<HalfVector> {
    if values.len() != DIM {
        return Err(crate::DbError::Invalid(format!(
            "a vector of {} dimensions where {DIM} are stored",
            values.len()
        )));
    }
    Ok(HalfVector::from_f32_slice(values))
}

pub fn from_half(vector: &HalfVector) -> Vec<f32> {
    vector.to_vec().into_iter().map(half::f16::to_f32).collect()
}

/// Cosine similarity of two vectors of the same length; 0 for a zero vector.
pub fn cosine(a: &[f32], b: &[f32]) -> f32 {
    let (mut dot, mut norm_a, mut norm_b) = (0.0f32, 0.0f32, 0.0f32);
    for (x, y) in a.iter().zip(b) {
        dot += x * y;
        norm_a += x * x;
        norm_b += y * y;
    }
    if norm_a == 0.0 || norm_b == 0.0 {
        0.0
    } else {
        dot / (norm_a.sqrt() * norm_b.sqrt())
    }
}

#[cfg(test)]
mod tests;

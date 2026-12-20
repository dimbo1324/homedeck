//! Fitting the hot-score weights to the owner's 👍/👎 (spec §6.8, stage 5): logistic
//! regression by plain gradient descent with L2, on the features each digest item stored.
//! The fit is standardised so the step size suits every feature, then mapped back to the
//! features' own scale, clamped to non-negative (more activity is never colder) and
//! rescaled to the total of the configured weights so the penalties keep their meaning. A
//! fit that does not converge, or has too little to learn from, changes nothing.

use knowledge_core::hot::{Features, Weights, feature_vector};
use server_common::config::HotWeights;
use server_db::settings;
use sqlx::PgPool;

use super::model::weight_total;
use crate::error::Result;

pub const MIN_VERDICTS: usize = 30;
const MIN_PER_CLASS: usize = 5;
const DIM: usize = 9;
const LEARNING_RATE: f64 = 0.2;
const L2: f64 = 0.01;
const MAX_ITERATIONS: usize = 5000;
const TOLERANCE: f64 = 1e-9;

#[derive(Debug, Clone, Copy)]
pub struct Sample {
    pub x: [f64; DIM],
    pub liked: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    TooFewVerdicts(usize),
    NotFitted,
    Updated(usize),
}

#[derive(sqlx::FromRow)]
struct FeedbackRow {
    item_no: i32,
    verdict: String,
    items: serde_json::Value,
}

pub async fn refit(pool: &PgPool, prior: &HotWeights) -> Result<Outcome> {
    let samples = load_samples(pool).await?;
    if samples.len() < MIN_VERDICTS {
        return Ok(Outcome::TooFewVerdicts(samples.len()));
    }
    match fit(&samples, weight_total(prior)) {
        Some(weights) => {
            settings::set(pool, settings::keys::HOT_WEIGHTS_FITTED, &weights).await?;
            Ok(Outcome::Updated(samples.len()))
        }
        None => Ok(Outcome::NotFitted),
    }
}

async fn load_samples(pool: &PgPool) -> Result<Vec<Sample>> {
    let rows: Vec<FeedbackRow> = sqlx::query_as(
        "SELECT f.item_no, f.verdict, d.items FROM digest_feedback f
         JOIN digests d ON d.id = f.digest_id
         WHERE f.verdict IN ('up', 'down')",
    )
    .fetch_all(pool)
    .await?;
    Ok(rows.iter().filter_map(sample_of).collect())
}

fn sample_of(row: &FeedbackRow) -> Option<Sample> {
    let item = row.items.as_array()?.iter().find(|item| {
        item.get("no").and_then(serde_json::Value::as_i64) == Some(i64::from(row.item_no))
    })?;
    let features: Features = serde_json::from_value(item.get("features")?.clone()).ok()?;
    Some(Sample {
        x: feature_vector(&features),
        liked: row.verdict == "up",
    })
}

/// The weights, scaled to sum to `target_total`; `None` when the data cannot support a fit.
pub fn fit(samples: &[Sample], target_total: f64) -> Option<Weights> {
    let liked = samples.iter().filter(|sample| sample.liked).count();
    if liked < MIN_PER_CLASS || samples.len() - liked < MIN_PER_CLASS || target_total <= 0.0 {
        return None;
    }
    let n = samples.len() as f64;

    let mut mean = [0.0; DIM];
    for sample in samples {
        for (slot, value) in mean.iter_mut().zip(&sample.x) {
            *slot += value / n;
        }
    }
    let mut deviation = [0.0; DIM];
    for sample in samples {
        for j in 0..DIM {
            deviation[j] += (sample.x[j] - mean[j]).powi(2) / n;
        }
    }
    let deviation = deviation.map(f64::sqrt);
    let active: [bool; DIM] = std::array::from_fn(|j| deviation[j] > 1e-9);

    let standardised: Vec<[f64; DIM]> = samples
        .iter()
        .map(|sample| {
            std::array::from_fn(|j| {
                if active[j] {
                    (sample.x[j] - mean[j]) / deviation[j]
                } else {
                    0.0
                }
            })
        })
        .collect();

    let mut weights = [0.0f64; DIM];
    let mut bias = 0.0f64;
    let mut previous = f64::INFINITY;
    let mut converged = false;
    for _ in 0..MAX_ITERATIONS {
        let mut gradient = [0.0f64; DIM];
        let mut gradient_bias = 0.0f64;
        let mut loss = 0.0f64;
        for (sample, z) in samples.iter().zip(&standardised) {
            let target = if sample.liked { 1.0 } else { 0.0 };
            let logit = bias + weights.iter().zip(z).map(|(w, x)| w * x).sum::<f64>();
            let p = 1.0 / (1.0 + (-logit).exp());
            loss -= target * p.max(1e-12).ln() + (1.0 - target) * (1.0 - p).max(1e-12).ln();
            let error = p - target;
            gradient_bias += error;
            for j in 0..DIM {
                gradient[j] += error * z[j];
            }
        }
        loss = loss / n + 0.5 * L2 * weights.iter().map(|w| w * w).sum::<f64>();
        if !loss.is_finite() {
            return None;
        }
        for j in 0..DIM {
            weights[j] -= LEARNING_RATE * (gradient[j] / n + L2 * weights[j]);
        }
        bias -= LEARNING_RATE * gradient_bias / n;
        if (previous - loss).abs() < TOLERANCE {
            converged = true;
            break;
        }
        previous = loss;
    }
    if !converged {
        return None;
    }

    let raw: [f64; DIM] = std::array::from_fn(|j| {
        if active[j] {
            (weights[j] / deviation[j]).max(0.0)
        } else {
            0.0
        }
    });
    let total: f64 = raw.iter().sum();
    if !total.is_finite() || total < 1e-9 {
        return None;
    }
    let scaled = raw.map(|value| value * target_total / total);
    Some(Weights {
        msgs: scaled[0],
        authors: scaled[1],
        replies: scaled[2],
        views: scaled[3],
        forwards: scaled[4],
        reactions: scaled[5],
        spread: scaled[6],
        trend: scaled[7],
        relevance: scaled[8],
    })
}

#[cfg(test)]
mod tests;

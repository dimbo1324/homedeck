//! Where a digest's candidates come from: the `hot_items` analytics stored for a matching
//! period, restricted to the digest's chats, or — when there are none — the same candidates
//! computed here (`compute`). The formula itself is `knowledge_core::hot` in both cases.

use std::collections::HashSet;

use jiff::{SignedDuration, Timestamp};
use knowledge_core::hot::{Features, Penalties, Weights};
use serde::Deserialize;
use server_common::config::ServerConfig;
use server_db::settings;
use sqlx::PgPool;

use crate::compute;
use crate::error::Result;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Thread { chat_id: i64, thread_id: i64 },
    Cluster { cluster_id: i64 },
    Topic { topic_id: i64 },
}

impl Kind {
    pub fn parse(item_type: &str, item_id: &str) -> Option<Self> {
        match item_type {
            "thread" => {
                let (chat, thread) = item_id.split_once(':')?;
                Some(Self::Thread {
                    chat_id: chat.parse().ok()?,
                    thread_id: thread.parse().ok()?,
                })
            }
            "dup_cluster" => Some(Self::Cluster {
                cluster_id: item_id.parse().ok()?,
            }),
            "topic" => Some(Self::Topic {
                topic_id: item_id.parse().ok()?,
            }),
            _ => None,
        }
    }

    pub fn item_type(self) -> &'static str {
        match self {
            Self::Thread { .. } => "thread",
            Self::Cluster { .. } => "dup_cluster",
            Self::Topic { .. } => "topic",
        }
    }

    pub fn item_id(self) -> String {
        match self {
            Self::Thread { chat_id, thread_id } => format!("{chat_id}:{thread_id}"),
            Self::Cluster { cluster_id } => cluster_id.to_string(),
            Self::Topic { topic_id } => topic_id.to_string(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct Candidate {
    pub kind: Kind,
    pub score: f64,
    pub features: Features,
    pub chat_ids: Vec<i64>,
    pub label: Option<String>,
    pub terms: Vec<String>,
}

#[derive(Deserialize)]
struct Payload {
    features: Features,
    #[serde(default)]
    chat_ids: Vec<i64>,
    label: Option<String>,
    #[serde(default)]
    terms: Vec<String>,
}

#[derive(sqlx::FromRow)]
struct HotRow {
    item_type: String,
    item_id: String,
    score: f64,
    features: serde_json::Value,
}

pub async fn weights(pool: &PgPool, config: &ServerConfig) -> Result<(Weights, Penalties)> {
    let fitted: Option<Weights> = settings::get(pool, settings::keys::HOT_WEIGHTS_FITTED).await?;
    let w = &config.hot.weights;
    let p = &config.hot.penalties;
    Ok((
        fitted.unwrap_or(Weights {
            msgs: w.msgs,
            authors: w.authors,
            replies: w.replies,
            views: w.views,
            forwards: w.forwards,
            reactions: w.reactions,
            spread: w.spread,
            trend: w.trend,
            relevance: w.relevance,
        }),
        Penalties {
            spam: p.spam,
            service: p.service,
            stickers_only: p.stickers_only,
        },
    ))
}

pub async fn load(
    pool: &PgPool,
    config: &ServerConfig,
    from: Timestamp,
    to: Timestamp,
    scope: &[i64],
) -> Result<Vec<Candidate>> {
    let stored = from_hot_items(pool, from, to, scope).await?;
    if !stored.is_empty() {
        return Ok(stored);
    }
    let (weights, penalties) = weights(pool, config).await?;
    compute::candidates(pool, from, to, scope, &weights, &penalties).await
}

async fn from_hot_items(
    pool: &PgPool,
    from: Timestamp,
    to: Timestamp,
    scope: &[i64],
) -> Result<Vec<Candidate>> {
    let length = (to.as_second() - from.as_second()).max(1);
    let tolerance = SignedDuration::from_secs((length / 24).clamp(600, 6 * 3600));
    let bounds = |at: Timestamp| {
        (
            server_db::to_db(at.checked_sub(tolerance).unwrap_or(at)),
            server_db::to_db(at.checked_add(tolerance).unwrap_or(at)),
        )
    };
    let ((from_lo, from_hi), (to_lo, to_hi)) = (bounds(from), bounds(to));
    let periods: Vec<(jiff_sqlx::Timestamp, jiff_sqlx::Timestamp)> = sqlx::query_as(
        "SELECT DISTINCT period_from, period_to FROM hot_items
         WHERE period_from >= $1 AND period_from <= $2 AND period_to >= $3 AND period_to <= $4",
    )
    .bind(from_lo)
    .bind(from_hi)
    .bind(to_lo)
    .bind(to_hi)
    .fetch_all(pool)
    .await?;
    let distance = |(start, end): &(jiff_sqlx::Timestamp, jiff_sqlx::Timestamp)| {
        (start.to_jiff().as_second() - from.as_second()).abs()
            + (end.to_jiff().as_second() - to.as_second()).abs()
    };
    let Some(best) = periods.iter().min_by_key(|period| distance(period)) else {
        return Ok(Vec::new());
    };
    let rows: Vec<HotRow> = sqlx::query_as(
        "SELECT item_type, item_id, score, features FROM hot_items
         WHERE period_from = $1 AND period_to = $2 ORDER BY score DESC LIMIT 500",
    )
    .bind(best.0)
    .bind(best.1)
    .fetch_all(pool)
    .await?;
    let allowed: HashSet<i64> = scope.iter().copied().collect();
    Ok(rows
        .into_iter()
        .filter_map(|row| {
            let kind = Kind::parse(&row.item_type, &row.item_id)?;
            let payload: Payload = serde_json::from_value(row.features).ok()?;
            let chat_ids: Vec<i64> = payload
                .chat_ids
                .into_iter()
                .filter(|chat| allowed.contains(chat))
                .collect();
            if chat_ids.is_empty() {
                return None;
            }
            let mut features = payload.features;
            features.chats = chat_ids.len() as f64;
            Some(Candidate {
                kind,
                score: row.score,
                features,
                chat_ids,
                label: payload.label,
                terms: payload.terms,
            })
        })
        .collect())
}

#[cfg(test)]
mod tests;

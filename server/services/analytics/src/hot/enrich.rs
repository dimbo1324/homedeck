//! What is too costly to aggregate for every candidate: the profile relevance, the trend,
//! the replies of a cluster, the authors of a topic (a HyperLogLog over a stream of senders,
//! so a huge topic costs no sort) and a few member messages that show what it is about.

use std::collections::HashMap;

use knowledge_core::terms;
use sqlx::PgPool;

use super::model::{Candidate, ItemKind, Window};
use super::trend;
use crate::error::Result;
use crate::sketch::HyperLogLog;

const TREND_TERMS: usize = 5;
const SAMPLE_TEXTS: i64 = 40;
const SAMPLE_MEMBERS: i64 = 8;

pub async fn enrich(
    pool: &PgPool,
    window: Window,
    periods: usize,
    candidate: &mut Candidate,
) -> Result<()> {
    let (from, to) = (server_db::to_db(window.from), server_db::to_db(window.to));
    match candidate.kind {
        ItemKind::Thread { chat_id, thread_id } => {
            let relevance: (Option<f64>,) = sqlx::query_as(
                "SELECT max(r.score)::float8 FROM thread_members tm
                 JOIN relevance r ON r.chat_id = tm.chat_id AND r.msg_id = tm.msg_id
                 WHERE tm.chat_id = $1 AND tm.thread_id = $2",
            )
            .bind(chat_id)
            .bind(thread_id)
            .fetch_one(pool)
            .await?;
            candidate.features.relevance = relevance.0.unwrap_or(0.0);

            let texts: Vec<(String,)> = sqlx::query_as(
                "SELECT text FROM messages
                 WHERE chat_id = $1 AND thread_id = $2 AND date >= $3 AND date < $4
                   AND deleted_at IS NULL AND text IS NOT NULL
                 ORDER BY msg_id LIMIT $5",
            )
            .bind(chat_id)
            .bind(thread_id)
            .bind(from)
            .bind(to)
            .bind(SAMPLE_TEXTS)
            .fetch_all(pool)
            .await?;
            candidate.terms = top_terms(texts.iter().map(|(text,)| text.as_str()));
            candidate.features.z_trend =
                trend::term_z(pool, &candidate.chat_ids, &candidate.terms, window, periods).await?;

            let members: Vec<(i64, i64)> = sqlx::query_as(
                "SELECT chat_id, msg_id FROM messages
                 WHERE chat_id = $1 AND thread_id = $2 AND date >= $3 AND date < $4
                   AND deleted_at IS NULL AND service IS NULL
                 ORDER BY COALESCE(views, 0) / 100 + COALESCE(forwards, 0) * 2 + COALESCE(reactions_total, 0) DESC, msg_id
                 LIMIT $5",
            )
            .bind(chat_id)
            .bind(thread_id)
            .bind(from)
            .bind(to)
            .bind(SAMPLE_MEMBERS)
            .fetch_all(pool)
            .await?;
            candidate.members = members;
        }
        ItemKind::Cluster { cluster_id } => {
            let relevance: (Option<f64>,) = sqlx::query_as(
                "SELECT max(r.score)::float8 FROM dup_members dm
                 JOIN relevance r ON r.chat_id = dm.chat_id AND r.msg_id = dm.msg_id
                 WHERE dm.cluster_id = $1",
            )
            .bind(cluster_id)
            .fetch_one(pool)
            .await?;
            candidate.features.relevance = relevance.0.unwrap_or(0.0);

            let replies: (i64,) = sqlx::query_as(
                "SELECT count(*)::int8 FROM dup_members dm
                 JOIN messages r ON r.chat_id = dm.chat_id AND r.reply_to = dm.msg_id
                 WHERE dm.cluster_id = $1 AND r.date >= $2 AND r.date < $3 AND r.deleted_at IS NULL",
            )
            .bind(cluster_id)
            .bind(from)
            .bind(to)
            .fetch_one(pool)
            .await?;
            candidate.features.replies = replies.0 as f64;
            candidate.features.z_trend =
                trend::cluster_z(pool, cluster_id, candidate.features.msgs, window, periods)
                    .await?;

            let members: Vec<(i64, i64)> = sqlx::query_as(
                "SELECT m.chat_id, m.msg_id FROM dup_members dm
                 JOIN messages m ON m.chat_id = dm.chat_id AND m.msg_id = dm.msg_id
                 WHERE dm.cluster_id = $1 AND m.date >= $2 AND m.date < $3 AND m.deleted_at IS NULL
                 ORDER BY m.date, m.chat_id, m.msg_id LIMIT $4",
            )
            .bind(cluster_id)
            .bind(from)
            .bind(to)
            .bind(SAMPLE_MEMBERS)
            .fetch_all(pool)
            .await?;
            candidate.members = members;
        }
        ItemKind::Topic { topic_id } => {
            let relevance: (Option<f64>,) = sqlx::query_as(
                "SELECT max(r.score)::float8 FROM message_topics mt
                 JOIN relevance r ON r.chat_id = mt.chat_id AND r.msg_id = mt.msg_id
                 WHERE mt.topic_id = $1",
            )
            .bind(topic_id)
            .fetch_one(pool)
            .await?;
            candidate.features.relevance = relevance.0.unwrap_or(0.0);

            let senders: Vec<(i64,)> = sqlx::query_as(
                "SELECT m.sender_id FROM message_topics mt
                 JOIN messages m ON m.chat_id = mt.chat_id AND m.msg_id = mt.msg_id
                 WHERE mt.topic_id = $1 AND m.date >= $2 AND m.date < $3
                   AND m.deleted_at IS NULL AND m.sender_id IS NOT NULL",
            )
            .bind(topic_id)
            .bind(from)
            .bind(to)
            .fetch_all(pool)
            .await?;
            let mut authors = HyperLogLog::new();
            for (sender,) in senders {
                authors.add_i64(sender);
            }
            candidate.features.authors = authors.estimate() as f64;
            candidate.features.z_trend =
                trend::term_z(pool, &candidate.chat_ids, &candidate.terms, window, periods).await?;

            let members: Vec<(i64, i64)> = sqlx::query_as(
                "SELECT m.chat_id, m.msg_id FROM message_topics mt
                 JOIN messages m ON m.chat_id = mt.chat_id AND m.msg_id = mt.msg_id
                 WHERE mt.topic_id = $1 AND m.date >= $2 AND m.date < $3 AND m.deleted_at IS NULL
                 ORDER BY mt.score DESC, m.msg_id LIMIT $4",
            )
            .bind(topic_id)
            .bind(from)
            .bind(to)
            .bind(SAMPLE_MEMBERS)
            .fetch_all(pool)
            .await?;
            candidate.members = members;
        }
    }
    Ok(())
}

/// The most frequent terms of a discussion's texts, longer phrases first among equals.
fn top_terms<'a>(texts: impl Iterator<Item = &'a str>) -> Vec<String> {
    let mut counts: HashMap<String, u32> = HashMap::new();
    for text in texts {
        for term in terms::terms(text) {
            *counts.entry(term).or_insert(0) += 1;
        }
    }
    let mut ranked: Vec<(String, u32)> = counts.into_iter().collect();
    ranked.sort_by(|a, b| {
        b.1.cmp(&a.1)
            .then_with(|| b.0.split(' ').count().cmp(&a.0.split(' ').count()))
            .then_with(|| a.0.cmp(&b.0))
    });
    ranked
        .into_iter()
        .take(TREND_TERMS)
        .map(|(term, _)| term)
        .collect()
}

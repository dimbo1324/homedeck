//! The fallback when analytics has stored nothing for the period: the same three kinds of
//! candidate, aggregated over the digest's chats. The trend term is left at 0 here (it needs
//! the term history that analytics keeps), so a fallback ranking leans on activity, spread
//! and relevance.

use jiff::Timestamp;
use knowledge_core::hot::{self, Penalties, Weights};
use sqlx::PgPool;

use crate::error::Result;
use crate::hot_source::{Candidate, Kind};

const LIMIT: i64 = 100;
const IS_STICKER: &str = "COALESCE(m.media ->> 'type', m.media ->> 'media_type') = 'sticker' AND COALESCE(m.text, '') = ''";

#[derive(sqlx::FromRow)]
struct Aggregate {
    id_a: i64,
    id_b: i64,
    label: Option<String>,
    keywords: Option<Vec<String>>,
    msgs: i64,
    authors: i64,
    replies: i64,
    views: i64,
    forwards: i64,
    reactions: i64,
    repeats: i64,
    services: i64,
    stickers: i64,
    chat_ids: Vec<i64>,
}

pub(crate) async fn candidates(
    pool: &PgPool,
    from: Timestamp,
    to: Timestamp,
    scope: &[i64],
    weights: &Weights,
    penalties: &Penalties,
) -> Result<Vec<Candidate>> {
    let (from, to) = (server_db::to_db(from), server_db::to_db(to));
    let threads: Vec<Aggregate> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT t.chat_id AS id_a, t.thread_id AS id_b, NULL::text AS label, NULL::text[] AS keywords,
                count(*)::int8 AS msgs, count(DISTINCT m.sender_id)::int8 AS authors,
                (count(*) FILTER (WHERE m.reply_to IS NOT NULL))::int8 AS replies,
                COALESCE(sum(m.views), 0)::int8 AS views, COALESCE(sum(m.forwards), 0)::int8 AS forwards,
                COALESCE(sum(m.reactions_total), 0)::int8 AS reactions,
                (count(m.text_hash) - count(DISTINCT m.text_hash))::int8 AS repeats,
                0::int8 AS services,
                (count(*) FILTER (WHERE {IS_STICKER}))::int8 AS stickers,
                ARRAY[t.chat_id] AS chat_ids
         FROM threads t JOIN messages m ON m.chat_id = t.chat_id AND m.thread_id = t.thread_id
         WHERE t.chat_id = ANY($3) AND t.last_at >= $1 AND t.last_at < $2
           AND m.date >= $1 AND m.date < $2 AND m.deleted_at IS NULL AND m.service IS NULL
         GROUP BY t.chat_id, t.thread_id
         ORDER BY count(*) + COALESCE(sum(m.forwards), 0) * 2 + COALESCE(sum(m.reactions_total), 0) DESC
         LIMIT $4"
    )))
    .bind(from)
    .bind(to)
    .bind(scope)
    .bind(LIMIT)
    .fetch_all(pool)
    .await?;
    let clusters: Vec<Aggregate> = sqlx::query_as(
        "SELECT c.cluster_id AS id_a, 0::int8 AS id_b, NULL::text AS label, NULL::text[] AS keywords,
                count(*)::int8 AS msgs, count(DISTINCT m.sender_id)::int8 AS authors, 0::int8 AS replies,
                COALESCE(sum(m.views), 0)::int8 AS views, COALESCE(sum(m.forwards), 0)::int8 AS forwards,
                COALESCE(sum(m.reactions_total), 0)::int8 AS reactions,
                0::int8 AS repeats, 0::int8 AS services, 0::int8 AS stickers,
                array_agg(DISTINCT m.chat_id) AS chat_ids
         FROM dup_clusters c
         JOIN dup_members dm ON dm.cluster_id = c.cluster_id
         JOIN messages m ON m.chat_id = dm.chat_id AND m.msg_id = dm.msg_id
         WHERE c.copies >= 2 AND m.chat_id = ANY($3) AND m.date >= $1 AND m.date < $2 AND m.deleted_at IS NULL
         GROUP BY c.cluster_id HAVING count(*) >= 2
         ORDER BY count(*) * 2 + count(DISTINCT m.chat_id) * 5 + COALESCE(sum(m.forwards), 0) * 2 DESC
         LIMIT $4",
    )
    .bind(from)
    .bind(to)
    .bind(scope)
    .bind(LIMIT)
    .fetch_all(pool)
    .await?;
    let topics: Vec<Aggregate> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT t.topic_id AS id_a, 0::int8 AS id_b, t.label, t.keywords,
                count(*)::int8 AS msgs, count(DISTINCT m.sender_id)::int8 AS authors,
                (count(*) FILTER (WHERE m.reply_to IS NOT NULL))::int8 AS replies,
                COALESCE(sum(m.views), 0)::int8 AS views, COALESCE(sum(m.forwards), 0)::int8 AS forwards,
                COALESCE(sum(m.reactions_total), 0)::int8 AS reactions, 0::int8 AS repeats,
                (count(*) FILTER (WHERE m.service IS NOT NULL))::int8 AS services,
                (count(*) FILTER (WHERE {IS_STICKER}))::int8 AS stickers,
                array_agg(DISTINCT m.chat_id) AS chat_ids
         FROM topics t
         JOIN message_topics mt ON mt.topic_id = t.topic_id
         JOIN messages m ON m.chat_id = mt.chat_id AND m.msg_id = mt.msg_id
         WHERE t.period_from < $2 AND t.period_to > $1 AND m.chat_id = ANY($3)
           AND m.date >= $1 AND m.date < $2 AND m.deleted_at IS NULL
         GROUP BY t.topic_id, t.label, t.keywords HAVING count(*) >= 2
         ORDER BY count(*) + COALESCE(sum(m.forwards), 0) * 2 + COALESCE(sum(m.reactions_total), 0) DESC
         LIMIT $4"
    )))
    .bind(from)
    .bind(to)
    .bind(scope)
    .bind(LIMIT)
    .fetch_all(pool)
    .await?;

    let mut out = Vec::new();
    for (rows, which) in [(threads, 0u8), (clusters, 1), (topics, 2)] {
        for row in rows {
            let kind = match which {
                0 => Kind::Thread {
                    chat_id: row.id_a,
                    thread_id: row.id_b,
                },
                1 => Kind::Cluster {
                    cluster_id: row.id_a,
                },
                _ => Kind::Topic { topic_id: row.id_a },
            };
            let relevance = relevance_of(pool, kind).await?;
            let mut features = hot::Features {
                msgs: row.msgs as f64,
                authors: row.authors as f64,
                replies: row.replies as f64,
                views: row.views as f64,
                forwards: row.forwards as f64,
                reactions: row.reactions as f64,
                chats: row.chat_ids.len() as f64,
                relevance,
                ..hot::Features::default()
            };
            features.spam = match kind {
                Kind::Thread { .. } => row.authors <= 1 && row.repeats >= 3,
                Kind::Cluster { .. } => row.authors <= 1 && row.msgs >= 3,
                Kind::Topic { .. } => false,
            };
            features.service = row.services * 2 > row.msgs;
            features.stickers_only = row.msgs > 0 && row.stickers == row.msgs;
            let terms = row
                .keywords
                .unwrap_or_default()
                .iter()
                .take(5)
                .map(|keyword| knowledge_core::text::search_key(keyword))
                .filter(|keyword| !keyword.is_empty())
                .collect();
            out.push(Candidate {
                kind,
                score: hot::score(&features, weights, penalties),
                features,
                chat_ids: row.chat_ids,
                label: row.label,
                terms,
            });
        }
    }
    Ok(out)
}

async fn relevance_of(pool: &PgPool, kind: Kind) -> Result<f64> {
    let row: (Option<f64>,) = match kind {
        Kind::Thread { chat_id, thread_id } => {
            sqlx::query_as(
                "SELECT max(r.score)::float8 FROM thread_members tm
                 JOIN relevance r ON r.chat_id = tm.chat_id AND r.msg_id = tm.msg_id
                 WHERE tm.chat_id = $1 AND tm.thread_id = $2",
            )
            .bind(chat_id)
            .bind(thread_id)
            .fetch_one(pool)
            .await?
        }
        Kind::Cluster { cluster_id } => {
            sqlx::query_as(
                "SELECT max(r.score)::float8 FROM dup_members dm
                 JOIN relevance r ON r.chat_id = dm.chat_id AND r.msg_id = dm.msg_id WHERE dm.cluster_id = $1",
            )
            .bind(cluster_id)
            .fetch_one(pool)
            .await?
        }
        Kind::Topic { topic_id } => {
            sqlx::query_as(
                "SELECT max(r.score)::float8 FROM message_topics mt
                 JOIN relevance r ON r.chat_id = mt.chat_id AND r.msg_id = mt.msg_id WHERE mt.topic_id = $1",
            )
            .bind(topic_id)
            .fetch_one(pool)
            .await?
        }
    };
    Ok(row.0.unwrap_or(0.0))
}

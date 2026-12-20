//! The three kinds of candidate (spec §6.8): discussions, clusters of duplicates and topic
//! clusters, each aggregated over the messages that fall inside the window. A SQL ordering by
//! a rough activity measure keeps the most active few hundred; the exact score comes later.

use sqlx::PgPool;

use super::model::{Candidate, ItemKind, Window, base_features};
use crate::error::Result;

pub const PER_KIND_LIMIT: i64 = 150;

const IS_STICKER: &str = "COALESCE(m.media ->> 'type', m.media ->> 'media_type') = 'sticker' AND COALESCE(m.text, '') = ''";

#[derive(sqlx::FromRow)]
struct ThreadRow {
    chat_id: i64,
    thread_id: i64,
    msgs: i64,
    authors: i64,
    replies: i64,
    views: i64,
    forwards: i64,
    reactions: i64,
    repeats: i64,
    stickers: i64,
}

pub async fn threads(pool: &PgPool, window: Window) -> Result<Vec<Candidate>> {
    let rows: Vec<ThreadRow> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT t.chat_id, t.thread_id,
                count(*)::int8 AS msgs,
                count(DISTINCT m.sender_id)::int8 AS authors,
                (count(*) FILTER (WHERE m.reply_to IS NOT NULL))::int8 AS replies,
                COALESCE(sum(m.views), 0)::int8 AS views,
                COALESCE(sum(m.forwards), 0)::int8 AS forwards,
                COALESCE(sum(m.reactions_total), 0)::int8 AS reactions,
                (count(m.text_hash) - count(DISTINCT m.text_hash))::int8 AS repeats,
                (count(*) FILTER (WHERE {IS_STICKER}))::int8 AS stickers
         FROM threads t
         JOIN chats c ON c.chat_id = t.chat_id AND c.enabled
         JOIN messages m ON m.chat_id = t.chat_id AND m.thread_id = t.thread_id
         WHERE t.last_at >= $1 AND t.last_at < $2
           AND m.date >= $1 AND m.date < $2 AND m.deleted_at IS NULL AND m.service IS NULL
         GROUP BY t.chat_id, t.thread_id
         ORDER BY count(*) + COALESCE(sum(m.forwards), 0) * 2 + COALESCE(sum(m.reactions_total), 0)
                  + COALESCE(sum(m.views), 0) / 200.0 DESC
         LIMIT $3"
    )))
    .bind(server_db::to_db(window.from))
    .bind(server_db::to_db(window.to))
    .bind(PER_KIND_LIMIT)
    .fetch_all(pool)
    .await?;
    Ok(rows
        .into_iter()
        .map(|row| {
            let mut features = base_features(
                row.msgs,
                row.authors,
                row.replies,
                row.views,
                row.forwards,
                row.reactions,
                1,
            );
            features.spam = row.authors <= 1 && row.repeats >= 3;
            features.stickers_only = row.msgs > 0 && row.stickers == row.msgs;
            Candidate {
                kind: ItemKind::Thread {
                    chat_id: row.chat_id,
                    thread_id: row.thread_id,
                },
                chat_ids: vec![row.chat_id],
                features,
                terms: Vec::new(),
                label: None,
                members: Vec::new(),
            }
        })
        .collect())
}

#[derive(sqlx::FromRow)]
struct ClusterRow {
    cluster_id: i64,
    msgs: i64,
    authors: i64,
    views: i64,
    forwards: i64,
    reactions: i64,
    chat_ids: Vec<i64>,
}

pub async fn clusters(pool: &PgPool, window: Window) -> Result<Vec<Candidate>> {
    let rows: Vec<ClusterRow> = sqlx::query_as(
        "SELECT c.cluster_id,
                count(*)::int8 AS msgs,
                count(DISTINCT m.sender_id)::int8 AS authors,
                COALESCE(sum(m.views), 0)::int8 AS views,
                COALESCE(sum(m.forwards), 0)::int8 AS forwards,
                COALESCE(sum(m.reactions_total), 0)::int8 AS reactions,
                array_agg(DISTINCT m.chat_id) AS chat_ids
         FROM dup_clusters c
         JOIN dup_members dm ON dm.cluster_id = c.cluster_id
         JOIN messages m ON m.chat_id = dm.chat_id AND m.msg_id = dm.msg_id
         JOIN chats ch ON ch.chat_id = m.chat_id AND ch.enabled
         WHERE c.copies >= 2 AND c.last_at >= $1 AND c.first_at < $2
           AND m.date >= $1 AND m.date < $2 AND m.deleted_at IS NULL
         GROUP BY c.cluster_id
         HAVING count(*) >= 2
         ORDER BY count(*) * 2 + count(DISTINCT m.chat_id) * 5 + COALESCE(sum(m.forwards), 0) * 2
                  + COALESCE(sum(m.reactions_total), 0) + COALESCE(sum(m.views), 0) / 200.0 DESC
         LIMIT $3",
    )
    .bind(server_db::to_db(window.from))
    .bind(server_db::to_db(window.to))
    .bind(PER_KIND_LIMIT)
    .fetch_all(pool)
    .await?;
    Ok(rows
        .into_iter()
        .map(|row| {
            let mut features = base_features(
                row.msgs,
                row.authors,
                0,
                row.views,
                row.forwards,
                row.reactions,
                row.chat_ids.len(),
            );
            features.spam = row.authors <= 1 && row.msgs >= 3;
            Candidate {
                kind: ItemKind::Cluster {
                    cluster_id: row.cluster_id,
                },
                chat_ids: row.chat_ids,
                features,
                terms: Vec::new(),
                label: None,
                members: Vec::new(),
            }
        })
        .collect())
}

#[derive(sqlx::FromRow)]
struct TopicRow {
    topic_id: i64,
    label: String,
    keywords: Vec<String>,
    msgs: i64,
    replies: i64,
    views: i64,
    forwards: i64,
    reactions: i64,
    services: i64,
    stickers: i64,
    chat_ids: Vec<i64>,
}

pub async fn topics(pool: &PgPool, window: Window) -> Result<Vec<Candidate>> {
    let rows: Vec<TopicRow> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT t.topic_id, t.label, t.keywords,
                count(*)::int8 AS msgs,
                (count(*) FILTER (WHERE m.reply_to IS NOT NULL))::int8 AS replies,
                COALESCE(sum(m.views), 0)::int8 AS views,
                COALESCE(sum(m.forwards), 0)::int8 AS forwards,
                COALESCE(sum(m.reactions_total), 0)::int8 AS reactions,
                (count(*) FILTER (WHERE m.service IS NOT NULL))::int8 AS services,
                (count(*) FILTER (WHERE {IS_STICKER}))::int8 AS stickers,
                array_agg(DISTINCT m.chat_id) AS chat_ids
         FROM topics t
         JOIN message_topics mt ON mt.topic_id = t.topic_id
         JOIN messages m ON m.chat_id = mt.chat_id AND m.msg_id = mt.msg_id
         JOIN chats ch ON ch.chat_id = m.chat_id AND ch.enabled
         WHERE t.period_from < $2 AND t.period_to > $1
           AND m.date >= $1 AND m.date < $2 AND m.deleted_at IS NULL
         GROUP BY t.topic_id, t.label, t.keywords
         HAVING count(*) >= 2
         ORDER BY count(*) + COALESCE(sum(m.forwards), 0) * 2 + COALESCE(sum(m.reactions_total), 0)
                  + COALESCE(sum(m.views), 0) / 200.0 DESC
         LIMIT $3"
    )))
    .bind(server_db::to_db(window.from))
    .bind(server_db::to_db(window.to))
    .bind(PER_KIND_LIMIT)
    .fetch_all(pool)
    .await?;
    Ok(rows
        .into_iter()
        .map(|row| {
            let mut features = base_features(
                row.msgs,
                0,
                row.replies,
                row.views,
                row.forwards,
                row.reactions,
                row.chat_ids.len(),
            );
            features.service = row.services * 2 > row.msgs;
            features.stickers_only = row.stickers == row.msgs;
            Candidate {
                kind: ItemKind::Topic {
                    topic_id: row.topic_id,
                },
                chat_ids: row.chat_ids,
                features,
                terms: row
                    .keywords
                    .iter()
                    .take(5)
                    .map(|keyword| knowledge_core::text::search_key(keyword))
                    .filter(|k| !k.is_empty())
                    .collect(),
                label: Some(row.label),
                members: Vec::new(),
            }
        })
        .collect())
}

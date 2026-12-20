//! Members of a candidate and their embeddings: the mean vector stands for the candidate in
//! MMR, and the members closest to it are what the model reads.

use jiff::Timestamp;
use pgvector::HalfVector;
use server_db::vector;
use sqlx::PgPool;

use crate::error::Result;
use crate::hot_source::Kind;

const MEMBER_CAP: i64 = 300;

pub type MemberId = (i64, i64);

/// The candidate's messages in the period, newest first, limited to the digest's chats.
pub async fn member_ids(
    pool: &PgPool,
    kind: Kind,
    from: Timestamp,
    to: Timestamp,
    scope: &[i64],
) -> Result<Vec<MemberId>> {
    let (from, to) = (server_db::to_db(from), server_db::to_db(to));
    let rows: Vec<MemberId> = match kind {
        Kind::Thread { chat_id, thread_id } => {
            sqlx::query_as(
                "SELECT chat_id, msg_id FROM messages
                 WHERE chat_id = $1 AND thread_id = $2 AND chat_id = ANY($3) AND date >= $4 AND date < $5
                   AND deleted_at IS NULL AND service IS NULL
                 ORDER BY date DESC LIMIT $6",
            )
            .bind(chat_id)
            .bind(thread_id)
            .bind(scope)
            .bind(from)
            .bind(to)
            .bind(MEMBER_CAP)
            .fetch_all(pool)
            .await?
        }
        Kind::Cluster { cluster_id } => {
            sqlx::query_as(
                "SELECT m.chat_id, m.msg_id FROM dup_members dm
                 JOIN messages m ON m.chat_id = dm.chat_id AND m.msg_id = dm.msg_id
                 WHERE dm.cluster_id = $1 AND m.chat_id = ANY($2) AND m.date >= $3 AND m.date < $4 AND m.deleted_at IS NULL
                 ORDER BY m.date DESC LIMIT $5",
            )
            .bind(cluster_id)
            .bind(scope)
            .bind(from)
            .bind(to)
            .bind(MEMBER_CAP)
            .fetch_all(pool)
            .await?
        }
        Kind::Topic { topic_id } => {
            sqlx::query_as(
                "SELECT m.chat_id, m.msg_id FROM message_topics mt
                 JOIN messages m ON m.chat_id = mt.chat_id AND m.msg_id = mt.msg_id
                 WHERE mt.topic_id = $1 AND m.chat_id = ANY($2) AND m.date >= $3 AND m.date < $4 AND m.deleted_at IS NULL
                 ORDER BY mt.score DESC, m.date DESC LIMIT $5",
            )
            .bind(topic_id)
            .bind(scope)
            .bind(from)
            .bind(to)
            .bind(MEMBER_CAP)
            .fetch_all(pool)
            .await?
        }
    };
    Ok(rows)
}

async fn vectors(pool: &PgPool, ids: &[MemberId]) -> Result<Vec<(MemberId, Vec<f32>)>> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let chats: Vec<i64> = ids.iter().map(|(chat, _)| *chat).collect();
    let msgs: Vec<i64> = ids.iter().map(|(_, msg)| *msg).collect();
    let rows: Vec<(i64, i64, HalfVector)> = sqlx::query_as(
        "SELECT e.chat_id, e.msg_id, e.vec
         FROM unnest($1::int8[], $2::int8[]) AS q(chat_id, msg_id)
         JOIN embeddings e ON e.chat_id = q.chat_id AND e.msg_id = q.msg_id AND e.kind = 'text'",
    )
    .bind(&chats)
    .bind(&msgs)
    .fetch_all(pool)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(chat, msg, vec)| ((chat, msg), vector::from_half(&vec)))
        .filter(|(_, vec)| vec.len() == vector::DIM)
        .collect())
}

/// The mean of the members' embeddings; `None` when none of them has one.
pub async fn centroid(pool: &PgPool, ids: &[MemberId]) -> Result<Option<Vec<f32>>> {
    let vectors = vectors(pool, ids).await?;
    if vectors.is_empty() {
        return Ok(None);
    }
    let mut sum = vec![0.0f32; vector::DIM];
    for (_, vec) in &vectors {
        for (slot, value) in sum.iter_mut().zip(vec) {
            *slot += value;
        }
    }
    let count = vectors.len() as f32;
    Ok(Some(sum.into_iter().map(|value| value / count).collect()))
}

/// Up to `limit` members, the closest to the centroid first; members without an embedding
/// follow in their own order, so a candidate nobody embedded still has something to read.
pub async fn central(
    pool: &PgPool,
    ids: &[MemberId],
    centroid: Option<&[f32]>,
    limit: usize,
) -> Result<Vec<MemberId>> {
    let mut ranked: Vec<(MemberId, f32)> = match centroid {
        Some(centroid) => vectors(pool, ids)
            .await?
            .into_iter()
            .map(|(id, vec)| (id, vector::cosine(&vec, centroid)))
            .collect(),
        None => Vec::new(),
    };
    ranked.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    let mut chosen: Vec<MemberId> = ranked.into_iter().map(|(id, _)| id).take(limit).collect();
    for id in ids {
        if chosen.len() >= limit {
            break;
        }
        if !chosen.contains(id) {
            chosen.push(*id);
        }
    }
    Ok(chosen)
}

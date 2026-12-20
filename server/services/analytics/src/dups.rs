//! Exact and near duplicates (spec §6.8). A cluster exists only once a second copy does; its
//! members are rows of `dup_members`. Exact copies share a `text_hash`; near copies are
//! within a Hamming distance of 3 on the SimHash, found through the four 16-bit bands.
//!
//! Every statement here is idempotent: a member is counted only when its row was really
//! inserted, so a redelivered event changes nothing.

use jiff::{SignedDuration, Timestamp};
use knowledge_core::{simhash, text};
use sqlx::{PgConnection, PgPool};

use crate::error::Result;
use crate::messages::MessageRow;

const NEAR_WINDOW_DAYS: i64 = 30;
const NEAR_CANDIDATES: i64 = 256;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Keys {
    pub text_hash: Option<i64>,
    pub simhash: Option<i64>,
}

pub fn keys_for(text: Option<&str>) -> Keys {
    match text.map(str::trim) {
        Some(body) if !body.is_empty() => Keys {
            text_hash: text::text_hash(body),
            simhash: simhash::simhash64(body),
        },
        _ => Keys {
            text_hash: None,
            simhash: None,
        },
    }
}

#[derive(Debug, sqlx::FromRow)]
struct Membership {
    exact: bool,
    cluster_hash: Option<i64>,
    cluster_simhash: Option<i64>,
}

#[derive(Debug, sqlx::FromRow)]
struct ClusterInfo {
    cluster_id: i64,
    text_hash: Option<i64>,
}

#[derive(Debug, sqlx::FromRow)]
struct Partner {
    chat_id: i64,
    msg_id: i64,
    date: jiff_sqlx::Timestamp,
    simhash: Option<i64>,
}

pub struct DupIndex {
    pool: PgPool,
    gate: tokio::sync::Mutex<()>,
}

impl DupIndex {
    pub fn new(pool: PgPool) -> Self {
        Self {
            pool,
            gate: tokio::sync::Mutex::new(()),
        }
    }

    /// Brings a message's hashes, bands and cluster membership in line with its text.
    pub async fn sync(&self, row: &MessageRow) -> Result<()> {
        let keys = if row.is_countable() {
            keys_for(row.text.as_deref())
        } else {
            Keys {
                text_hash: None,
                simhash: None,
            }
        };
        let _gate = self.gate.lock().await;
        let mut tx = self.pool.begin().await?;
        if row.is_countable() {
            store_keys(&mut tx, row, &keys).await?;
        }
        reconcile(&mut tx, row, &keys).await?;
        tx.commit().await?;
        Ok(())
    }

    /// A deleted message leaves its cluster and its bands; the cluster's counts follow.
    pub async fn remove(&self, chat_id: i64, msg_ids: &[i64]) -> Result<()> {
        let _gate = self.gate.lock().await;
        let mut tx = self.pool.begin().await?;
        for msg_id in msg_ids {
            let simhash: Option<(Option<i64>,)> = sqlx::query_as(
                "SELECT simhash FROM messages WHERE chat_id = $1 AND msg_id = $2 ORDER BY date LIMIT 1",
            )
            .bind(chat_id)
            .bind(msg_id)
            .fetch_optional(&mut *tx)
            .await?;
            if let Some((Some(fingerprint),)) = simhash {
                delete_bands(&mut tx, chat_id, *msg_id, fingerprint).await?;
            }
            leave_cluster(&mut tx, chat_id, *msg_id).await?;
        }
        tx.commit().await?;
        Ok(())
    }
}

fn band_arguments(fingerprint: i64) -> (Vec<i16>, Vec<i32>) {
    let values = simhash::bands(fingerprint);
    ((0..values.len() as i16).collect(), values.to_vec())
}

async fn delete_bands(
    conn: &mut PgConnection,
    chat_id: i64,
    msg_id: i64,
    fingerprint: i64,
) -> Result<()> {
    let (bands, values) = band_arguments(fingerprint);
    sqlx::query(
        "DELETE FROM simhash_bands b USING unnest($1::int2[], $2::int4[]) AS q(band, value)
         WHERE b.band = q.band AND b.value = q.value AND b.chat_id = $3 AND b.msg_id = $4",
    )
    .bind(&bands)
    .bind(&values)
    .bind(chat_id)
    .bind(msg_id)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

async fn store_keys(conn: &mut PgConnection, row: &MessageRow, keys: &Keys) -> Result<()> {
    if row.simhash != keys.simhash
        && let Some(old) = row.simhash
    {
        delete_bands(conn, row.chat_id, row.msg_id, old).await?;
    }
    sqlx::query(
        "UPDATE messages SET text_hash = $4, simhash = $5
         WHERE chat_id = $1 AND msg_id = $2 AND date = $3
           AND (text_hash IS DISTINCT FROM $4 OR simhash IS DISTINCT FROM $5)",
    )
    .bind(row.chat_id)
    .bind(row.msg_id)
    .bind(row.date)
    .bind(keys.text_hash)
    .bind(keys.simhash)
    .execute(&mut *conn)
    .await?;
    if let Some(fingerprint) = keys.simhash {
        let (bands, values) = band_arguments(fingerprint);
        sqlx::query(
            "INSERT INTO simhash_bands (band, value, chat_id, msg_id, simhash, date)
             SELECT q.band, q.value, $3, $4, $5, $6 FROM unnest($1::int2[], $2::int4[]) AS q(band, value)
             ON CONFLICT DO NOTHING",
        )
        .bind(&bands)
        .bind(&values)
        .bind(row.chat_id)
        .bind(row.msg_id)
        .bind(fingerprint)
        .bind(row.date)
        .execute(&mut *conn)
        .await?;
    }
    Ok(())
}

fn still_valid(membership: &Membership, keys: &Keys) -> bool {
    if membership.exact {
        keys.text_hash.is_some() && membership.cluster_hash == keys.text_hash
    } else {
        matches!(
            (membership.cluster_simhash, keys.simhash),
            (Some(cluster), Some(mine)) if simhash::is_near_copy(cluster, mine)
        )
    }
}

async fn reconcile(conn: &mut PgConnection, row: &MessageRow, keys: &Keys) -> Result<()> {
    let existing: Option<Membership> = sqlx::query_as(
        "SELECT m.exact, c.text_hash AS cluster_hash, c.simhash AS cluster_simhash
         FROM dup_members m JOIN dup_clusters c ON c.cluster_id = m.cluster_id
         WHERE m.chat_id = $1 AND m.msg_id = $2",
    )
    .bind(row.chat_id)
    .bind(row.msg_id)
    .fetch_optional(&mut *conn)
    .await?;
    if let Some(membership) = &existing {
        if still_valid(membership, keys) {
            return Ok(());
        }
        leave_cluster(conn, row.chat_id, row.msg_id).await?;
    }
    if keys.text_hash.is_none() && keys.simhash.is_none() {
        return Ok(());
    }

    if let Some(hash) = keys.text_hash {
        if let Some(cluster) = cluster_by_hash(conn, hash).await? {
            join(conn, cluster.cluster_id, row, true).await?;
            return Ok(());
        }
        if let Some(partner) = exact_partner(conn, row, hash).await? {
            let cluster = cluster_of(conn, &partner).await?;
            let cluster_id = match cluster {
                Some(info) => info.cluster_id,
                None => create_cluster(conn, &partner, Some(hash)).await?,
            };
            join_partner(conn, cluster_id, &partner, true).await?;
            join(conn, cluster_id, row, true).await?;
            return Ok(());
        }
    }

    if let Some(fingerprint) = keys.simhash
        && let Some(partner) = near_partner(conn, row, fingerprint).await?
    {
        let (cluster_id, exact) = match cluster_of(conn, &partner).await? {
            Some(info) => (
                info.cluster_id,
                keys.text_hash.is_some() && info.text_hash == keys.text_hash,
            ),
            None => (create_cluster(conn, &partner, None).await?, false),
        };
        join_partner(conn, cluster_id, &partner, false).await?;
        join(conn, cluster_id, row, exact).await?;
    }
    Ok(())
}

async fn cluster_by_hash(conn: &mut PgConnection, hash: i64) -> Result<Option<ClusterInfo>> {
    Ok(
        sqlx::query_as("SELECT cluster_id, text_hash FROM dup_clusters WHERE text_hash = $1")
            .bind(hash)
            .fetch_optional(&mut *conn)
            .await?,
    )
}

async fn cluster_of(conn: &mut PgConnection, partner: &Partner) -> Result<Option<ClusterInfo>> {
    Ok(sqlx::query_as(
        "SELECT c.cluster_id, c.text_hash FROM dup_members m
         JOIN dup_clusters c ON c.cluster_id = m.cluster_id
         WHERE m.chat_id = $1 AND m.msg_id = $2",
    )
    .bind(partner.chat_id)
    .bind(partner.msg_id)
    .fetch_optional(&mut *conn)
    .await?)
}

async fn exact_partner(
    conn: &mut PgConnection,
    row: &MessageRow,
    hash: i64,
) -> Result<Option<Partner>> {
    Ok(sqlx::query_as(
        "SELECT chat_id, msg_id, date, simhash FROM messages
         WHERE text_hash = $1 AND NOT (chat_id = $2 AND msg_id = $3)
           AND deleted_at IS NULL AND service IS NULL
         ORDER BY date, chat_id, msg_id LIMIT 1",
    )
    .bind(hash)
    .bind(row.chat_id)
    .bind(row.msg_id)
    .fetch_optional(&mut *conn)
    .await?)
}

/// The earliest message within the window whose fingerprint is within the Hamming limit.
/// A band row whose message has since changed its fingerprint is stale and ignored.
async fn near_partner(
    conn: &mut PgConnection,
    row: &MessageRow,
    fingerprint: i64,
) -> Result<Option<Partner>> {
    let (bands, values) = band_arguments(fingerprint);
    let window = SignedDuration::from_hours(24 * NEAR_WINDOW_DAYS);
    let at = row.at();
    let from = at.checked_sub(window).unwrap_or(Timestamp::MIN);
    let to = at.checked_add(window).unwrap_or(Timestamp::MAX);
    let candidates: Vec<Partner> = sqlx::query_as(
        "SELECT b.chat_id, b.msg_id, b.date, b.simhash
         FROM unnest($1::int2[], $2::int4[]) AS q(band, value)
         JOIN simhash_bands b ON b.band = q.band AND b.value = q.value
         JOIN messages m ON m.chat_id = b.chat_id AND m.msg_id = b.msg_id AND m.date = b.date
         WHERE b.date >= $3 AND b.date <= $4 AND NOT (b.chat_id = $5 AND b.msg_id = $6)
           AND m.deleted_at IS NULL AND m.simhash = b.simhash
         ORDER BY b.date, b.chat_id, b.msg_id
         LIMIT $7",
    )
    .bind(&bands)
    .bind(&values)
    .bind(server_db::to_db(from))
    .bind(server_db::to_db(to))
    .bind(row.chat_id)
    .bind(row.msg_id)
    .bind(NEAR_CANDIDATES)
    .fetch_all(&mut *conn)
    .await?;
    Ok(candidates.into_iter().find(|candidate| {
        candidate
            .simhash
            .is_some_and(|other| simhash::is_near_copy(other, fingerprint))
    }))
}

async fn create_cluster(
    conn: &mut PgConnection,
    first: &Partner,
    text_hash: Option<i64>,
) -> Result<i64> {
    let (cluster_id,): (i64,) = sqlx::query_as(
        "INSERT INTO dup_clusters (text_hash, simhash, first_chat_id, first_msg_id, first_at, last_at, copies, chats, chat_ids)
         VALUES ($1, $2, $3, $4, $5, $5, 0, 0, '{}')
         ON CONFLICT (text_hash) WHERE text_hash IS NOT NULL DO UPDATE SET last_at = dup_clusters.last_at
         RETURNING cluster_id",
    )
    .bind(text_hash)
    .bind(first.simhash)
    .bind(first.chat_id)
    .bind(first.msg_id)
    .bind(first.date)
    .fetch_one(&mut *conn)
    .await?;
    Ok(cluster_id)
}

async fn join_partner(
    conn: &mut PgConnection,
    cluster_id: i64,
    partner: &Partner,
    exact: bool,
) -> Result<()> {
    add_member(
        conn,
        cluster_id,
        partner.chat_id,
        partner.msg_id,
        partner.date.to_jiff(),
        exact,
    )
    .await?;
    Ok(())
}

async fn join(
    conn: &mut PgConnection,
    cluster_id: i64,
    row: &MessageRow,
    exact: bool,
) -> Result<()> {
    add_member(conn, cluster_id, row.chat_id, row.msg_id, row.at(), exact).await?;
    Ok(())
}

/// Adds a member and moves the cluster's counts by one, but only when the row is new.
async fn add_member(
    conn: &mut PgConnection,
    cluster_id: i64,
    chat_id: i64,
    msg_id: i64,
    date: Timestamp,
    exact: bool,
) -> Result<bool> {
    let inserted = sqlx::query(
        "INSERT INTO dup_members (chat_id, msg_id, cluster_id, exact) VALUES ($1, $2, $3, $4)
         ON CONFLICT (chat_id, msg_id) DO NOTHING",
    )
    .bind(chat_id)
    .bind(msg_id)
    .bind(cluster_id)
    .bind(exact)
    .execute(&mut *conn)
    .await?
    .rows_affected()
        == 1;
    if !inserted {
        return Ok(false);
    }
    sqlx::query(
        "UPDATE dup_clusters SET
            copies = copies + 1,
            chat_ids = CASE WHEN $2 = ANY(chat_ids) THEN chat_ids ELSE array_append(chat_ids, $2) END,
            chats = CASE WHEN $2 = ANY(chat_ids) THEN chats ELSE chats + 1 END,
            last_at = GREATEST(last_at, $3),
            first_chat_id = CASE WHEN $3 < first_at THEN $2 ELSE first_chat_id END,
            first_msg_id = CASE WHEN $3 < first_at THEN $4 ELSE first_msg_id END,
            first_at = LEAST(first_at, $3)
         WHERE cluster_id = $1",
    )
    .bind(cluster_id)
    .bind(chat_id)
    .bind(server_db::to_db(date))
    .bind(msg_id)
    .execute(&mut *conn)
    .await?;
    Ok(true)
}

/// Removes a message from its cluster, if it is in one, and recomputes the cluster's counts
/// from the members that remain. A cluster left without members is deleted.
async fn leave_cluster(conn: &mut PgConnection, chat_id: i64, msg_id: i64) -> Result<()> {
    let removed: Option<(i64,)> = sqlx::query_as(
        "DELETE FROM dup_members WHERE chat_id = $1 AND msg_id = $2 RETURNING cluster_id",
    )
    .bind(chat_id)
    .bind(msg_id)
    .fetch_optional(&mut *conn)
    .await?;
    let Some((cluster_id,)) = removed else {
        return Ok(());
    };
    let (copies, chat_ids): (i64, Option<Vec<i64>>) = sqlx::query_as(
        "SELECT count(*), array_agg(DISTINCT chat_id) FROM dup_members WHERE cluster_id = $1",
    )
    .bind(cluster_id)
    .fetch_one(&mut *conn)
    .await?;
    if copies == 0 {
        sqlx::query("DELETE FROM dup_clusters WHERE cluster_id = $1")
            .bind(cluster_id)
            .execute(&mut *conn)
            .await?;
        return Ok(());
    }
    let chat_ids = chat_ids.unwrap_or_default();
    let first: Option<(i64, i64, jiff_sqlx::Timestamp)> = sqlx::query_as(
        "SELECT m.chat_id, m.msg_id, ms.date FROM dup_members m
         JOIN messages ms ON ms.chat_id = m.chat_id AND ms.msg_id = m.msg_id
         WHERE m.cluster_id = $1 ORDER BY ms.date, m.chat_id, m.msg_id LIMIT 1",
    )
    .bind(cluster_id)
    .fetch_optional(&mut *conn)
    .await?;
    let last: Option<(jiff_sqlx::Timestamp,)> = sqlx::query_as(
        "SELECT ms.date FROM dup_members m
         JOIN messages ms ON ms.chat_id = m.chat_id AND ms.msg_id = m.msg_id
         WHERE m.cluster_id = $1 ORDER BY ms.date DESC LIMIT 1",
    )
    .bind(cluster_id)
    .fetch_optional(&mut *conn)
    .await?;
    sqlx::query(
        "UPDATE dup_clusters SET copies = $2, chats = $3, chat_ids = $4,
            first_chat_id = COALESCE($5, first_chat_id), first_msg_id = COALESCE($6, first_msg_id),
            first_at = COALESCE($7, first_at), last_at = COALESCE($8, last_at)
         WHERE cluster_id = $1",
    )
    .bind(cluster_id)
    .bind(i32::try_from(copies).unwrap_or(i32::MAX))
    .bind(i32::try_from(chat_ids.len()).unwrap_or(i32::MAX))
    .bind(&chat_ids)
    .bind(first.as_ref().map(|(chat, _, _)| *chat))
    .bind(first.as_ref().map(|(_, msg, _)| *msg))
    .bind(first.as_ref().map(|(_, _, date)| *date))
    .bind(last.map(|(date,)| date))
    .execute(&mut *conn)
    .await?;
    Ok(())
}

#[cfg(test)]
mod tests;

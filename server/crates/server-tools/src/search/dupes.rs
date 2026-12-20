//! Copies of one text: hidden by default, with a count of how many there are and in how many
//! other chats (spec F-SR-4). A copy is known by its cluster (`dup_members`) once analytics has
//! seen it, else by its `text_hash`.

use std::collections::{HashMap, HashSet};

use sqlx::{FromRow, PgPool};

use super::fuse::{Fused, MsgKey};
use crate::error::Result;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum GroupKey {
    Cluster(i64),
    Hash(i64),
    Single(MsgKey),
}

#[derive(Debug, Clone, Default)]
pub(crate) struct GroupInfo {
    /// Copies in the whole archive, the shown one included.
    pub copies: i64,
    pub chat_ids: Vec<i64>,
}

#[derive(Debug, Clone)]
pub(crate) struct Collapsed {
    pub fused: Fused,
    pub group: GroupKey,
    pub members: usize,
}

#[derive(FromRow)]
struct MemberRow {
    chat_id: i64,
    msg_id: i64,
    cluster_id: Option<i64>,
    text_hash: Option<i64>,
}

#[derive(FromRow)]
struct ClusterRow {
    cluster_id: i64,
    copies: i32,
    chat_ids: Vec<i64>,
}

#[derive(FromRow)]
struct HashRow {
    text_hash: i64,
    copies: i64,
    chat_ids: Vec<i64>,
}

pub(crate) struct Groups {
    of: HashMap<MsgKey, GroupKey>,
    info: HashMap<GroupKey, GroupInfo>,
}

impl Groups {
    pub(crate) fn group_of(&self, key: MsgKey) -> GroupKey {
        self.of.get(&key).copied().unwrap_or(GroupKey::Single(key))
    }

    pub(crate) fn info(&self, group: GroupKey) -> GroupInfo {
        self.info.get(&group).cloned().unwrap_or_default()
    }
}

pub(crate) async fn load(pool: &PgPool, fused: &[Fused]) -> Result<Groups> {
    let chat_ids: Vec<i64> = fused.iter().map(|f| f.key.chat_id).collect();
    let msg_ids: Vec<i64> = fused.iter().map(|f| f.key.msg_id).collect();
    let members: Vec<MemberRow> = sqlx::query_as(
        "SELECT m.chat_id, m.msg_id, d.cluster_id, m.text_hash
         FROM unnest($1::bigint[], $2::bigint[]) AS k(chat_id, msg_id)
         JOIN messages m ON m.chat_id = k.chat_id AND m.msg_id = k.msg_id
         LEFT JOIN dup_members d ON d.chat_id = m.chat_id AND d.msg_id = m.msg_id",
    )
    .bind(chat_ids)
    .bind(msg_ids)
    .fetch_all(pool)
    .await?;

    let mut of = HashMap::new();
    let mut clusters = HashSet::new();
    let mut hashes = HashSet::new();
    for member in &members {
        let key = MsgKey {
            chat_id: member.chat_id,
            msg_id: member.msg_id,
        };
        if let Some(cluster) = member.cluster_id {
            of.insert(key, GroupKey::Cluster(cluster));
            clusters.insert(cluster);
        } else if let Some(hash) = member.text_hash {
            of.insert(key, GroupKey::Hash(hash));
            hashes.insert(hash);
        }
    }

    let mut info = HashMap::new();
    if !clusters.is_empty() {
        let rows: Vec<ClusterRow> = sqlx::query_as(
            "SELECT cluster_id, copies, chat_ids FROM dup_clusters WHERE cluster_id = ANY($1)",
        )
        .bind(clusters.into_iter().collect::<Vec<_>>())
        .fetch_all(pool)
        .await?;
        for row in rows {
            info.insert(
                GroupKey::Cluster(row.cluster_id),
                GroupInfo {
                    copies: i64::from(row.copies),
                    chat_ids: row.chat_ids,
                },
            );
        }
    }
    if !hashes.is_empty() {
        let rows: Vec<HashRow> = sqlx::query_as(
            "SELECT text_hash, count(*) AS copies, array_agg(DISTINCT chat_id) AS chat_ids
             FROM messages WHERE text_hash = ANY($1) AND deleted_at IS NULL GROUP BY text_hash",
        )
        .bind(hashes.into_iter().collect::<Vec<_>>())
        .fetch_all(pool)
        .await?;
        for row in rows {
            info.insert(
                GroupKey::Hash(row.text_hash),
                GroupInfo {
                    copies: row.copies,
                    chat_ids: row.chat_ids,
                },
            );
        }
    }
    Ok(Groups { of, info })
}

/// One entry per group, in the order its best member appears; the entry shown is the
/// earliest member among the results, which carries the best member's score.
pub(crate) fn collapse(fused: Vec<Fused>, groups: &Groups) -> Vec<Collapsed> {
    let mut order: Vec<GroupKey> = Vec::new();
    let mut by_group: HashMap<GroupKey, Collapsed> = HashMap::new();
    for item in fused {
        let group = groups.group_of(item.key);
        match by_group.get_mut(&group) {
            None => {
                order.push(group);
                by_group.insert(
                    group,
                    Collapsed {
                        fused: item,
                        group,
                        members: 1,
                    },
                );
            }
            Some(existing) => {
                existing.members += 1;
                if item.date < existing.fused.date {
                    existing.fused = Fused {
                        score: existing.fused.score,
                        ..item
                    };
                }
            }
        }
    }
    order
        .into_iter()
        .filter_map(|group| by_group.remove(&group))
        .collect()
}

/// `(other copies, other chats carrying a copy)` of the shown message.
pub(crate) fn copy_counts(entry: &Collapsed, groups: &Groups) -> (i64, i64) {
    let info = groups.info(entry.group);
    let members = i64::try_from(entry.members).unwrap_or(i64::MAX);
    let copies = (info.copies - 1).max(members - 1).max(0);
    let chats = info
        .chat_ids
        .iter()
        .filter(|chat_id| **chat_id != entry.fused.key.chat_id)
        .count();
    (copies, i64::try_from(chats).unwrap_or(i64::MAX))
}

#[cfg(test)]
mod tests;

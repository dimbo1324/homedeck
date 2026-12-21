//! `hdctl check` writes an invented chat, and this removes it from the index afterwards
//! (Q73 item 7). The chat is `server_common::selfcheck::CHAT_ID`, a constant of the server:
//! the route takes no id, so it cannot be pointed at a real chat, and every statement below is
//! bound to that one id. It is the owner's door like a cleanup (`require_owner`), audited
//! before and after, and it exists only here: neither the agent nor `server-tools` has a path
//! to it (a test over their sources keeps it so).
//!
//! The archive folder on disk is removed by `hdctl check` itself; the data streams are left
//! alone, so events of the chat still in flight can bring a few rows back. `hdctl check` waits
//! for the queues to drain and purges again until a run finds nothing.

use serde_json::json;
use server_common::api::{SelfcheckPurge, SelfcheckPurged};
use server_common::logging::{note, observe};
use server_common::process;
use server_common::selfcheck::CHAT_ID;
use sqlx::PgPool;

use crate::auth::Caller;
use crate::cleanup::{CleanupError, require_owner};
use crate::state::AppState;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Bind {
    ChatId,
    ChatIdText,
}

pub(crate) struct Statement {
    pub(crate) table: &'static str,
    pub(crate) sql: &'static str,
    pub(crate) bind: Bind,
}

const fn by_id(table: &'static str, sql: &'static str) -> Statement {
    Statement {
        table,
        sql,
        bind: Bind::ChatId,
    }
}

const fn by_text(table: &'static str, sql: &'static str) -> Statement {
    Statement {
        table,
        sql,
        bind: Bind::ChatIdText,
    }
}

/// In the order that leaves nothing pointing at what is gone. The agent's conversations and
/// cached answers are found by the id in their scope or citations, which only this chat has.
pub(crate) const STATEMENTS: &[Statement] = &[
    by_text(
        "answer_cache",
        "DELETE FROM answer_cache
         WHERE position($1::text in scope::text) > 0 OR position($1::text in sources::text) > 0",
    ),
    by_text(
        "agent_conversations",
        "DELETE FROM agent_conversations
         WHERE position($1::text in scope::text) > 0
            OR id IN (SELECT conversation_id FROM agent_turns
                      WHERE position($1::text in citations::text) > 0)",
    ),
    by_id(
        "links",
        "DELETE FROM links
         WHERE url_hash IN (SELECT url_hash FROM message_links WHERE chat_id = $1)
           AND NOT EXISTS (SELECT 1 FROM message_links other
                           WHERE other.url_hash = links.url_hash AND other.chat_id <> $1)",
    ),
    by_id(
        "message_links",
        "DELETE FROM message_links WHERE chat_id = $1 OR internal_chat_id = $1",
    ),
    by_id("message_media", "DELETE FROM message_media WHERE chat_id = $1"),
    by_id("embeddings", "DELETE FROM embeddings WHERE chat_id = $1"),
    by_id("message_topics", "DELETE FROM message_topics WHERE chat_id = $1"),
    by_id("relevance", "DELETE FROM relevance WHERE chat_id = $1"),
    by_id("dup_members", "DELETE FROM dup_members WHERE chat_id = $1"),
    by_id(
        "dup_clusters",
        "DELETE FROM dup_clusters
         WHERE first_chat_id = $1
           AND NOT EXISTS (SELECT 1 FROM dup_members m WHERE m.cluster_id = dup_clusters.cluster_id)",
    ),
    by_id("simhash_bands", "DELETE FROM simhash_bands WHERE chat_id = $1"),
    by_id("thread_members", "DELETE FROM thread_members WHERE chat_id = $1"),
    by_id("threads", "DELETE FROM threads WHERE chat_id = $1"),
    by_id("sketches", "DELETE FROM sketches WHERE chat_id = $1"),
    by_id("term_daily", "DELETE FROM term_daily WHERE chat_id = $1"),
    by_id("term_rollups", "DELETE FROM term_rollups WHERE chat_id = $1"),
    by_id("chat_daily", "DELETE FROM chat_daily WHERE chat_id = $1"),
    by_id("messages", "DELETE FROM messages WHERE chat_id = $1"),
    by_id(
        "archive_progress",
        "DELETE FROM archive_progress WHERE chat_id = $1",
    ),
    by_id("archive_state", "DELETE FROM archive_state WHERE chat_id = $1"),
    by_id("chats", "DELETE FROM chats WHERE chat_id = $1"),
];

async fn delete_in_one_transaction(pool: &PgPool) -> Result<SelfcheckPurge, sqlx::Error> {
    let mut tx = pool.begin().await?;
    sqlx::query("SET LOCAL lock_timeout = '30s'")
        .execute(&mut *tx)
        .await?;
    let mut removed = Vec::new();
    let mut total = 0_u64;
    for statement in STATEMENTS {
        let query = sqlx::query(statement.sql);
        let query = match statement.bind {
            Bind::ChatId => query.bind(CHAT_ID),
            Bind::ChatIdText => query.bind(CHAT_ID.to_string()),
        };
        let rows = query.execute(&mut *tx).await?.rows_affected();
        if rows > 0 {
            total = total.saturating_add(rows);
            removed.push(SelfcheckPurged {
                table: statement.table.to_string(),
                rows,
            });
        }
    }
    tx.commit().await?;
    Ok(SelfcheckPurge { removed, total })
}

pub(crate) async fn purge(
    state: &AppState,
    caller: &Caller,
) -> Result<SelfcheckPurge, CleanupError> {
    require_owner(caller)?;
    let _running = state
        .cleanup
        .running
        .try_lock()
        .map_err(|_| CleanupError::Busy)?;
    server_db::audit::record(
        &state.pool,
        &caller.actor,
        &caller.channel,
        "selfcheck.purge.started",
        json!({}),
        "started",
    )
    .await?;
    let span = process!("control.selfcheck_purge", actor = %caller.actor);
    let outcome = observe(span, async {
        let purged = delete_in_one_transaction(&state.pool).await?;
        note("rows", purged.total);
        note("tables", purged.removed.len());
        Ok::<_, CleanupError>(purged)
    })
    .await;
    let (result, label) = match &outcome {
        Ok(purged) => (json!({ "rows": purged.total }), "ok"),
        Err(_) => (json!({}), "failed"),
    };
    let recorded = server_db::audit::record(
        &state.pool,
        &caller.actor,
        &caller.channel,
        "selfcheck.purge.finished",
        result,
        label,
    )
    .await;
    if let Err(error) = recorded {
        tracing::error!(%error, "could not write the audit record of a finished self-check purge");
    }
    outcome
}

#[cfg(test)]
mod tests;

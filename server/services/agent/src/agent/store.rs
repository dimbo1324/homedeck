//! Conversations (`agent_conversations`, `agent_turns`): continue by id. The conversation's own
//! state (its scope, the senders' aliases, the messages tools returned) lives in the `scope`
//! column; a turn's `content` is the answer as the model wrote it, with raw markers, and its
//! `citations` are what the user was shown.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use server_common::api::Citation;
use server_db::PgPool;

use crate::error::AgentError;

const HISTORY_TURNS: i64 = 12;
const RETURNED_CAP: usize = 2000;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub(super) struct ConversationState {
    #[serde(default)]
    pub chat_ids: Option<Vec<i64>>,
    #[serde(default)]
    pub period: Option<String>,
    #[serde(default)]
    pub aliases: Vec<(i64, u32)>,
    #[serde(default)]
    pub returned: Vec<(i64, i64)>,
}

impl ConversationState {
    pub(super) fn cap(&mut self) {
        if self.returned.len() > RETURNED_CAP {
            let excess = self.returned.len() - RETURNED_CAP;
            self.returned.drain(..excess);
        }
    }
}

pub(super) struct StoredTurn {
    pub role: String,
    pub content: String,
}

pub(super) struct StoredConversation {
    pub state: ConversationState,
    pub turns: Vec<StoredTurn>,
}

pub(super) struct Exchange<'a> {
    pub conversation_id: &'a str,
    pub actor: &'a str,
    pub is_new: bool,
    pub state: &'a ConversationState,
    pub question: &'a str,
    pub answer_raw: &'a str,
    pub citations: &'a [Citation],
    pub model: &'a str,
    pub alias: Option<&'a str>,
    pub cached: bool,
}

#[derive(Clone)]
pub(super) struct ConversationStore {
    pool: PgPool,
}

impl ConversationStore {
    pub(super) fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    pub(super) async fn load(&self, id: &str) -> Result<Option<StoredConversation>, AgentError> {
        let scope: Option<(Value,)> =
            sqlx::query_as("SELECT scope FROM agent_conversations WHERE id = $1")
                .bind(id)
                .fetch_optional(&self.pool)
                .await?;
        let Some((scope,)) = scope else {
            return Ok(None);
        };
        let mut turns: Vec<(String, String)> = sqlx::query_as(
            "SELECT role, content FROM agent_turns WHERE conversation_id = $1 ORDER BY n DESC LIMIT $2",
        )
        .bind(id)
        .bind(HISTORY_TURNS)
        .fetch_all(&self.pool)
        .await?;
        turns.reverse();
        Ok(Some(StoredConversation {
            state: serde_json::from_value(scope).unwrap_or_default(),
            turns: turns
                .into_iter()
                .map(|(role, content)| StoredTurn { role, content })
                .collect(),
        }))
    }

    /// Writes the question and its answer together, so a failed answer leaves no orphan turn.
    /// Returns the answer's id, which ratings point at.
    pub(super) async fn save(&self, exchange: Exchange<'_>) -> Result<i64, AgentError> {
        let scope = serde_json::to_value(exchange.state)
            .map_err(|e| AgentError::Internal(e.to_string()))?;
        let citations = serde_json::to_value(exchange.citations)
            .map_err(|e| AgentError::Internal(e.to_string()))?;
        let mut tx = self.pool.begin().await?;
        if exchange.is_new {
            sqlx::query("INSERT INTO agent_conversations (id, actor, scope) VALUES ($1, $2, $3)")
                .bind(exchange.conversation_id)
                .bind(exchange.actor)
                .bind(&scope)
                .execute(&mut *tx)
                .await?;
        } else {
            sqlx::query(
                "UPDATE agent_conversations SET scope = $2, updated_at = now() WHERE id = $1",
            )
            .bind(exchange.conversation_id)
            .bind(&scope)
            .execute(&mut *tx)
            .await?;
        }
        let (next,): (i32,) = sqlx::query_as(
            "SELECT COALESCE(max(n), 0) + 1 FROM agent_turns WHERE conversation_id = $1",
        )
        .bind(exchange.conversation_id)
        .fetch_one(&mut *tx)
        .await?;
        sqlx::query(
            "INSERT INTO agent_turns (conversation_id, n, role, content) VALUES ($1, $2, 'user', $3)",
        )
        .bind(exchange.conversation_id)
        .bind(next)
        .bind(exchange.question)
        .execute(&mut *tx)
        .await?;
        let (answer_id,): (i64,) = sqlx::query_as(
            "INSERT INTO agent_turns (conversation_id, n, role, content, citations, model, alias, cached)
             VALUES ($1, $2, 'assistant', $3, $4, $5, $6, $7)
             RETURNING id",
        )
        .bind(exchange.conversation_id)
        .bind(next + 1)
        .bind(exchange.answer_raw)
        .bind(&citations)
        .bind(exchange.model)
        .bind(exchange.alias)
        .bind(exchange.cached)
        .fetch_one(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(answer_id)
    }
}

#[cfg(test)]
mod tests;

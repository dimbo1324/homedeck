//! The semantic cache of questions (spec F-AG-6, `answer_cache`). An answer is reused for the
//! same scope when the new question's embedding is at least `answer_cache_similarity` close, and
//! only while the scope has received nothing new: the chats' message counters and newest dates
//! are recorded with the answer, and a probe looks for messages ingested since.

use std::sync::Arc;

use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};
use knowledge_core::period::Period;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use server_common::api::Citation;
use server_common::time::local_day_start;
use server_tools::ToolEnv;
use sha2::{Digest, Sha256};
use sqlx::FromRow;

use crate::error::AgentError;

const PROBE_LOOKBACK: SignedDuration = SignedDuration::from_hours(72);

/// What makes two questions comparable: the chats and the period, to the day.
#[derive(Debug, Clone, Serialize)]
pub(super) struct CacheScope {
    pub chats: Option<Vec<i64>>,
    pub from: Option<i64>,
    pub to: Option<i64>,
    /// An answer made without the `local_only` chats is not the answer to give where they
    /// were read, and the other way round.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub public_only: bool,
}

impl CacheScope {
    pub(super) fn new(chats: Option<&[i64]>, period: Option<&Period>, zone: &TimeZone) -> Self {
        let mut chats = chats.map(<[i64]>::to_vec);
        if let Some(ids) = &mut chats {
            ids.sort_unstable();
            ids.dedup();
        }
        Self {
            chats,
            from: period.map(|p| local_day_start(p.from, zone).as_second()),
            to: period.map(|p| local_day_start(p.to, zone).as_second()),
            public_only: false,
        }
    }

    pub(super) fn public_only(mut self, public_only: bool) -> Self {
        self.public_only = public_only;
        self
    }

    pub(super) fn key(&self) -> String {
        let text = serde_json::to_string(self).unwrap_or_default();
        hex::encode(Sha256::digest(text.as_bytes()))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Watermark {
    pub messages: i64,
    pub last_at: Option<String>,
}

pub(super) struct CachedAnswer {
    pub raw: String,
    pub answer_md: String,
    pub citations: Vec<Citation>,
    pub unverified: Vec<String>,
    pub model: String,
}

#[derive(FromRow)]
struct Row {
    id: i64,
    answer: String,
    sources: Value,
    model: String,
    scope: Value,
    created_at: jiff_sqlx::Timestamp,
    similarity: f64,
}

#[derive(Clone)]
pub(super) struct AnswerCache {
    env: Arc<ToolEnv>,
}

impl AnswerCache {
    pub(super) fn new(env: Arc<ToolEnv>) -> Self {
        Self { env }
    }

    pub(super) async fn snapshot(&self, chats: Option<&[i64]>) -> Result<Watermark, AgentError> {
        let (messages, last_at): (i64, Option<jiff_sqlx::Timestamp>) = sqlx::query_as(
            "SELECT COALESCE(sum(message_count), 0)::bigint, max(last_at) FROM chats
             WHERE $1::bigint[] IS NULL OR chat_id = ANY($1)",
        )
        .bind(chats.map(<[i64]>::to_vec))
        .fetch_one(&self.env.pool)
        .await?;
        Ok(Watermark {
            messages,
            last_at: last_at.map(|at| server_db::from_db(at).to_string()),
        })
    }

    async fn ingested_since(
        &self,
        scope: &CacheScope,
        created: Timestamp,
    ) -> Result<bool, AgentError> {
        let mut from = created.checked_sub(PROBE_LOOKBACK).unwrap_or(created);
        if let Some(start) = scope.from.and_then(|s| Timestamp::from_second(s).ok()) {
            from = from.max(start);
        }
        let until = scope.to.and_then(|s| Timestamp::from_second(s).ok());
        let (found,): (bool,) = sqlx::query_as(
            "SELECT EXISTS (SELECT 1 FROM messages m
                            WHERE m.ingested_at > $1 AND m.date >= $2
                              AND ($3::timestamptz IS NULL OR m.date < $3)
                              AND ($4::bigint[] IS NULL OR m.chat_id = ANY($4)))",
        )
        .bind(server_db::to_db(created))
        .bind(server_db::to_db(from))
        .bind(until.map(server_db::to_db))
        .bind(scope.chats.clone())
        .fetch_one(&self.env.pool)
        .await?;
        Ok(found)
    }

    pub(super) async fn lookup(
        &self,
        vector: &[f32],
        scope: &CacheScope,
    ) -> Result<Option<CachedAnswer>, AgentError> {
        let half = server_db::vector::to_half(vector)?;
        let row: Option<Row> = sqlx::query_as(
            "SELECT id, answer, sources, model, scope, created_at,
                    (1 - (q_vec <=> $1))::float8 AS similarity
             FROM answer_cache
             WHERE scope_key = $2 AND expires_at > now()
             ORDER BY q_vec <=> $1 LIMIT 1",
        )
        .bind(half)
        .bind(scope.key())
        .fetch_optional(&self.env.pool)
        .await?;
        let Some(row) = row else { return Ok(None) };
        if row.similarity < f64::from(self.env.config.agent.answer_cache_similarity) {
            return Ok(None);
        }
        let recorded: Option<Watermark> = row
            .scope
            .get("watermark")
            .and_then(|mark| serde_json::from_value(mark.clone()).ok());
        let current = self.snapshot(scope.chats.as_deref()).await?;
        if recorded.as_ref() != Some(&current) {
            return Ok(None);
        }
        if self
            .ingested_since(scope, server_db::from_db(row.created_at))
            .await?
        {
            return Ok(None);
        }
        sqlx::query("UPDATE answer_cache SET hits = hits + 1 WHERE id = $1")
            .bind(row.id)
            .execute(&self.env.pool)
            .await?;
        let citations = row
            .sources
            .get("citations")
            .and_then(|value| serde_json::from_value(value.clone()).ok())
            .unwrap_or_default();
        let unverified = row
            .sources
            .get("unverified")
            .and_then(|value| serde_json::from_value(value.clone()).ok())
            .unwrap_or_default();
        let raw = row
            .sources
            .get("raw")
            .and_then(Value::as_str)
            .unwrap_or(&row.answer)
            .to_string();
        Ok(Some(CachedAnswer {
            raw,
            answer_md: row.answer,
            citations,
            unverified,
            model: row.model,
        }))
    }

    pub(super) async fn store(
        &self,
        question: &str,
        vector: &[f32],
        scope: &CacheScope,
        watermark: &Watermark,
        answer: &CachedAnswer,
    ) -> Result<(), AgentError> {
        let half = server_db::vector::to_half(vector)?;
        let hours = i32::try_from(self.env.config.agent.answer_cache_hours).unwrap_or(24);
        sqlx::query(
            "INSERT INTO answer_cache (question, q_vec, answer, sources, scope, scope_key, model, expires_at)
             VALUES ($1, $2, $3, $4, $5, $6, $7, now() + make_interval(hours => $8))",
        )
        .bind(question)
        .bind(half)
        .bind(&answer.answer_md)
        .bind(json!({ "raw": answer.raw, "citations": answer.citations, "unverified": answer.unverified }))
        .bind(json!({ "scope": scope, "watermark": watermark }))
        .bind(scope.key())
        .bind(&answer.model)
        .bind(hours)
        .execute(&self.env.pool)
        .await?;
        sqlx::query("DELETE FROM answer_cache WHERE expires_at < now() - interval '1 day'")
            .execute(&self.env.pool)
            .await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests;

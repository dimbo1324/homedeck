//! What a tool call runs with: the long-lived connections ([`ToolEnv`]), and who is asking and
//! what they may read ([`ToolContext`]).

use std::sync::{Arc, Mutex, MutexGuard};

use jiff::Timestamp;
use jiff::tz::TimeZone;
use knowledge_core::period::{Period, resolve_shorthand};
use redis::aio::ConnectionManager;
use serde::{Deserialize, Serialize};
use server_common::bus::Bus;
use server_common::config::ServerConfig;
use server_common::llm::LlmClient;
use server_common::privacy::LocalOnlyLookup;
use server_db::PgPool;

use crate::error::{Result, ToolError};
use crate::privacy::Aliases;

/// Everything a service builds once and shares between calls.
pub struct ToolEnv {
    pub pool: PgPool,
    pub bus: Bus,
    /// `None` when the cache is not reachable: search then runs uncached.
    pub valkey: Option<ConnectionManager>,
    pub llm: LlmClient,
    pub lookup: Arc<dyn LocalOnlyLookup>,
    pub config: ServerConfig,
    /// The owner's zone: for periods in words and for text a person reads. Storage is UTC.
    pub zone: TimeZone,
}

/// The chats a call may read.
#[derive(Debug, Clone)]
pub enum Access {
    All,
    Only(Vec<i64>),
}

impl Access {
    pub fn allows(&self, chat_id: i64) -> bool {
        match self {
            Self::All => true,
            Self::Only(ids) => ids.contains(&chat_id),
        }
    }

    /// `None` for every chat, else the allowed ids.
    pub fn ids(&self) -> Option<&[i64]> {
        match self {
            Self::All => None,
            Self::Only(ids) => Some(ids),
        }
    }

    /// Only the chats of `wanted` that this access also allows.
    pub fn narrow(&self, wanted: Vec<i64>) -> Self {
        let mut wanted = wanted;
        wanted.sort_unstable();
        wanted.dedup();
        match self {
            Self::All => Self::Only(wanted),
            Self::Only(allowed) => Self::Only(
                wanted
                    .into_iter()
                    .filter(|id| allowed.contains(id))
                    .collect(),
            ),
        }
    }
}

/// A message a tool returned, with what a citation needs to show it. A model may cite only
/// the messages the tools of its conversation returned.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SourceInfo {
    pub chat_id: i64,
    pub msg_id: i64,
    pub chat_title: String,
    pub date: Timestamp,
    pub link: Option<String>,
    pub snippet: String,
}

impl SourceInfo {
    pub fn marker(&self) -> String {
        marker(self.chat_id, self.msg_id)
    }
}

pub fn marker(chat_id: i64, msg_id: i64) -> String {
    format!("[c:{chat_id}:{msg_id}]")
}

#[derive(Clone)]
pub struct ToolContext {
    pub env: Arc<ToolEnv>,
    /// `tg:<id>`, `cli`, `mcp`, `system`: what the audit log records.
    pub actor: String,
    /// `agent`, `mcp`, `api`.
    pub channel: String,
    /// The chats the caller limited the work to; `None` is every chat.
    pub scope: Option<Vec<i64>>,
    /// A caller whose model is a cloud one (MCP) never reads a `local_only` chat.
    pub exclude_local_only: bool,
    pub now: Timestamp,
    /// A period fixed for the whole conversation; the model cannot change it.
    pub pinned_period: Option<Period>,
    pub aliases: Arc<Mutex<Aliases>>,
}

impl ToolContext {
    pub fn new(
        env: Arc<ToolEnv>,
        actor: impl Into<String>,
        channel: impl Into<String>,
        aliases: Arc<Mutex<Aliases>>,
    ) -> Self {
        Self {
            env,
            actor: actor.into(),
            channel: channel.into(),
            scope: None,
            exclude_local_only: false,
            now: Timestamp::now(),
            pinned_period: None,
            aliases,
        }
    }

    pub fn with_scope(mut self, scope: Option<Vec<i64>>) -> Self {
        self.scope = scope;
        self
    }

    pub fn with_pinned_period(mut self, period: Option<Period>) -> Self {
        self.pinned_period = period;
        self
    }

    pub fn excluding_local_only(mut self) -> Self {
        self.exclude_local_only = true;
        self
    }

    pub fn alias_of(&self, sender_id: Option<i64>) -> String {
        self.aliases().alias_of(sender_id)
    }

    fn aliases(&self) -> MutexGuard<'_, Aliases> {
        self.aliases
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    pub async fn access(&self) -> Result<Access> {
        if !self.exclude_local_only {
            return Ok(match &self.scope {
                Some(ids) => Access::Only(ids.clone()),
                None => Access::All,
            });
        }
        let rows: Vec<(i64,)> = sqlx::query_as(
            "SELECT chat_id FROM chats
             WHERE NOT local_only AND ($1::bigint[] IS NULL OR chat_id = ANY($1))",
        )
        .bind(self.scope.clone())
        .fetch_all(&self.env.pool)
        .await?;
        Ok(Access::Only(rows.into_iter().map(|(id,)| id).collect()))
    }

    /// The period of a call: the pinned one, else the words given, else none.
    pub fn period(&self, words: Option<&str>) -> Result<Option<Period>> {
        if let Some(pinned) = &self.pinned_period {
            return Ok(Some(pinned.clone()));
        }
        let Some(words) = words.map(str::trim).filter(|words| !words.is_empty()) else {
            return Ok(None);
        };
        self.resolve_period(words).map(Some)
    }

    pub fn resolve_period(&self, words: &str) -> Result<Period> {
        resolve_shorthand(words, self.now, &self.env.zone).ok_or_else(|| {
            ToolError::invalid(
                "this period is not understood; write it like \"last week\", \"7d\" or \
                 2026-11-01..2026-11-10",
            )
        })
    }
}

#[cfg(test)]
mod tests;

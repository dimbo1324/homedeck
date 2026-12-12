//! Payloads of the search commands and the `knowledge:index` event (Q69). A hit carries the
//! text of a message, written by a stranger: the interface shows it as plain text only.
//! Sender names and ids never appear here.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum KnowledgeIndexState {
    /// No archive has been looked at yet.
    Idle,
    Building,
    Ready,
    /// A pass ended, but some chats were being written to and are left for the next one.
    Partial,
    Error,
}

/// The index of the archive in use: the `knowledge:index` event and `knowledge_status`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct KnowledgeIndexStatus {
    pub state: KnowledgeIndexState,
    pub indexed: u64,
    pub total: u64,
    pub postponed: u64,
    pub error_code: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum KnowledgeSort {
    #[default]
    Newest,
    Oldest,
    Relevance,
}

/// What narrows a search besides its text. The booleans are the `has:link`, `has:media`,
/// `is:reply` and `is:deleted` filters of the query language.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct KnowledgeFilters {
    pub chat: Option<String>,
    pub period: Option<String>,
    pub links: bool,
    pub media: bool,
    pub replies: bool,
    pub deleted: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct KnowledgeHit {
    pub chat_id: i64,
    pub chat_title: String,
    pub msg_id: i64,
    /// UTC seconds.
    pub date: i64,
    pub text: String,
    pub edited: bool,
    pub deleted: bool,
    pub reply_to: Option<i64>,
    pub media_type: Option<String>,
    /// `None` for the demo archive, whose messages are not in Telegram.
    pub link: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct KnowledgePage {
    pub hits: Vec<KnowledgeHit>,
    pub total: u64,
    /// `false` when `total` stopped at the counting limit: "at least".
    pub total_is_exact: bool,
    /// Set when a text too short for the index was looked for in the newest messages only.
    pub searched_only_newest: Option<u64>,
    /// The bounds of every period in the query, as they were understood.
    pub periods: Vec<String>,
    pub index: KnowledgeIndexStatus,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct KnowledgeContextMessage {
    pub msg_id: i64,
    pub date: i64,
    pub text: String,
    pub edited: bool,
    pub deleted: bool,
    pub reply_to: Option<i64>,
    pub is_target: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct KnowledgeContext {
    pub chat_id: i64,
    pub chat_title: String,
    pub messages: Vec<KnowledgeContextMessage>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct KnowledgeResolvedPeriod {
    /// UTC seconds, inclusive.
    pub since: i64,
    /// UTC seconds, exclusive.
    pub until: i64,
    pub time_zone: String,
    pub label: String,
    pub source: String,
}

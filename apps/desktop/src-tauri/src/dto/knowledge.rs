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

// --- The knowledge base (stage T4): notes, saved queries, topics, packs ----------------

/// A message a note cites.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct KnowledgeSource {
    pub chat_id: i64,
    pub msg_id: i64,
}

/// A note of the user. `outdated` is true once its `valid_to` has passed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct KnowledgeNote {
    pub id: String,
    pub pack_id: String,
    pub title: String,
    /// Markdown, shown through the safe renderer only.
    pub body: String,
    pub tags: Vec<String>,
    pub valid_from: Option<i64>,
    pub valid_to: Option<i64>,
    /// `manual` or `assistant`.
    pub origin: String,
    pub conversation_id: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
    pub sources: Vec<KnowledgeSource>,
    pub outdated: bool,
}

/// A note to create (`id` empty) or to replace. Saved only on the person's own action.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct KnowledgeNoteInput {
    pub id: Option<String>,
    pub title: String,
    pub body: String,
    pub tags: Vec<String>,
    pub valid_from: Option<i64>,
    pub valid_to: Option<i64>,
    pub sources: Vec<KnowledgeSource>,
    pub conversation_id: Option<String>,
    /// The note began as an answer of the assistant.
    pub from_assistant: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct KnowledgeSavedQuery {
    pub id: String,
    pub title: String,
    pub query: String,
    pub filters: serde_json::Value,
    pub created_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct KnowledgeTopic {
    pub id: String,
    pub title: String,
    pub messages: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct KnowledgePackChat {
    pub chat_id: i64,
    pub title: String,
}

/// A knowledge pack: whole months of some chats, beside the archive or brought from elsewhere.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct KnowledgePack {
    pub id: String,
    pub title: String,
    pub created_at: i64,
    pub since: i64,
    /// Exclusive.
    pub until: i64,
    pub chats: Vec<KnowledgePackChat>,
    pub records: u64,
    pub bytes: u64,
    /// The assistant and the search see it.
    pub mounted: bool,
    pub path: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct KnowledgePackCheck {
    pub matched: u64,
    pub changed: Vec<String>,
    pub missing: Vec<String>,
    pub unlisted: Vec<String>,
}

/// Which months of which chats go into a new pack, or out of the live archive.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct KnowledgePackSelection {
    pub title: String,
    /// Empty means every chat.
    pub chats: Vec<i64>,
    /// `YYYY-MM`, both ends included.
    pub since_month: Option<String>,
    pub until_month: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct KnowledgePackOutcome {
    pub pack: KnowledgePack,
    /// Parts that left the live archive (moving out) or records it gained (merging back).
    pub changed: u64,
}

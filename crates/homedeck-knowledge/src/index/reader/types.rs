//! What a search asks and what it answers with.

use homedeck_chats::UtcSeconds;

pub const MAX_LIMIT: u32 = 100;
pub const MAX_CONTEXT: u32 = 100;
/// Matches are counted up to this many; above it the total is "at least".
pub const TOTAL_CAP: u64 = 10_000;
/// A text too short for trigrams is looked for in this many newest messages.
pub const SHORT_SCAN_ROWS: u64 = 20_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Sort {
    #[default]
    Newest,
    Oldest,
    /// Best match first. Without a word of three letters there is nothing to rank by, and the
    /// newest come first.
    Relevance,
}

/// What a search may do beyond what a [`SearchRequest`] says.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SearchOptions {
    /// Of messages with the same fingerprint, only the earliest one found is kept, with the
    /// number of other chats that carry it. Sorting by relevance is not available with it, and
    /// the newest come first instead.
    pub hide_duplicates: bool,
}

#[derive(Debug, Clone)]
pub struct SearchRequest<'a> {
    pub text: &'a str,
    /// Narrows the query from outside its text, in the same words as `chat:` and `period:`.
    pub chat: Option<&'a str>,
    pub period: Option<&'a str>,
    pub sort: Sort,
    pub limit: u32,
    pub offset: u32,
}

impl<'a> SearchRequest<'a> {
    pub fn new(text: &'a str) -> Self {
        Self {
            text,
            chat: None,
            period: None,
            sort: Sort::Newest,
            limit: 20,
            offset: 0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchHit {
    pub chat_id: i64,
    pub chat_title: String,
    pub msg_id: i64,
    pub date: UtcSeconds,
    pub text: String,
    pub edited: bool,
    pub deleted: bool,
    pub sender_id: Option<i64>,
    pub reply_to: Option<i64>,
    pub media_type: Option<String>,
    pub link: Option<String>,
    pub thread_id: Option<i64>,
    pub dup_key: Option<i64>,
    /// With [`SearchOptions::hide_duplicates`] and a fingerprint: the other chats that hold a
    /// copy of this message.
    pub also_in_chats: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchPage {
    pub hits: Vec<SearchHit>,
    pub total: u64,
    /// `false` when `total` stopped at [`TOTAL_CAP`].
    pub total_is_exact: bool,
    /// Set when a short text was looked for in the newest messages only: how many of them.
    pub searched_only_newest: Option<u64>,
    /// The bounds of every period in the query, as they were understood.
    pub periods: Vec<String>,
    /// Mounted packs that could not answer: their index is missing, or does not know a name
    /// the query uses.
    pub skipped_sources: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContextMessage {
    pub msg_id: i64,
    pub date: UtcSeconds,
    pub text: String,
    pub edited: bool,
    pub deleted: bool,
    pub sender_id: Option<i64>,
    pub reply_to: Option<i64>,
    pub is_target: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Context {
    pub chat_id: i64,
    pub chat_title: String,
    pub messages: Vec<ContextMessage>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatChoice {
    pub chat_id: i64,
    pub title: String,
    pub username: Option<String>,
    pub folder: String,
    pub messages: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IndexStatus {
    pub ready: bool,
    pub indexed: u64,
    pub total: u64,
    pub updated_at: Option<UtcSeconds>,
}

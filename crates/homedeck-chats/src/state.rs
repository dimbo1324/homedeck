//! `state.json`: a cache of one chat folder's parts, always written atomically.

use std::collections::BTreeMap;

use crate::time::UtcSeconds;

pub const STATE_VERSION: i64 = 1;

/// A chat worker's phase; [`Phase::as_str`] gives the on-disk words.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Phase {
    Recover,
    HeadBackfill,
    CatchUp,
    Live,
    Paused,
    NoAccess,
}

impl Phase {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Recover => "recover",
            Self::HeadBackfill => "head_backfill",
            Self::CatchUp => "catch_up",
            Self::Live => "live",
            Self::Paused => "paused",
            Self::NoAccess => "no_access",
        }
    }
}

/// What `state.json` keeps about one part. `records` counts every record; the ids are those
/// of messages only.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ChunkInfo {
    pub records: u64,
    pub first_id: i64,
    pub last_id: i64,
    pub bytes: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct BackfillState {
    pub done: bool,
    pub head_id: i64,
    pub oldest_done_id: i64,
    pub started_at: Option<UtcSeconds>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatState {
    pub v: i64,
    pub chat_id: i64,
    pub title: String,
    pub username: Option<String>,
    /// Kept as text: ChatImport stores whatever it read, and so does this crate.
    pub phase: String,
    pub last_id: i64,
    /// Nothing at or below this id is fetched by the collector on its own.
    pub floor_id: i64,
    pub floor_reason: Option<String>,
    pub last_recheck_at: Option<UtcSeconds>,
    pub newest_date: Option<UtcSeconds>,
    pub backfill: BackfillState,
    /// Keyed by part key (`2026-11_002`), which sorts from the oldest part to the newest.
    pub chunks: BTreeMap<String, ChunkInfo>,
    pub updated_at: UtcSeconds,
}

impl ChatState {
    pub fn new(chat_id: i64, title: &str, username: Option<&str>, now: UtcSeconds) -> Self {
        Self {
            v: STATE_VERSION,
            chat_id,
            title: title.to_string(),
            username: username.map(str::to_string),
            phase: Phase::HeadBackfill.as_str().to_string(),
            last_id: 0,
            floor_id: 0,
            floor_reason: None,
            last_recheck_at: None,
            newest_date: None,
            backfill: BackfillState::default(),
            chunks: BTreeMap::new(),
            updated_at: now,
        }
    }

    pub fn total_records(&self) -> u64 {
        self.chunks.values().map(|info| info.records).sum()
    }
}

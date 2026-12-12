//! `state.json`: a cache of one chat folder's parts, always written atomically.

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::Path;

use serde::{Serialize, Serializer};
use serde_json::{Map, Value};

use crate::error::{ChatsError, Result};
use crate::fileio::atomic_write;
use crate::layout::{STATE_FILE, parse_part_key};
use crate::record::read::{lenient_date, lenient_int, lenient_str, truthy};
use crate::record::write::escape_line_breaks;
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

/// The later of two optional moments; `None` only when both are.
pub fn later(first: Option<UtcSeconds>, second: Option<UtcSeconds>) -> Option<UtcSeconds> {
    first.max(second)
}

/// `Ok(None)` when `state.json` is missing or broken (rebuild it from the parts);
/// `Err(StateUnreadable)` when it exists but cannot be read at the moment (nothing may be
/// rebuilt over it).
pub fn load_state(folder: &Path) -> Result<Option<ChatState>> {
    let path = folder.join(STATE_FILE);
    let raw = match fs::read(&path) {
        Ok(raw) => raw,
        Err(error)
            if matches!(
                error.kind(),
                io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
            ) =>
        {
            return Ok(None);
        }
        Err(_) if path.is_dir() => return Ok(None),
        Err(source) => {
            return Err(ChatsError::StateUnreadable {
                folder: folder.to_path_buf(),
                source,
            });
        }
    };
    Ok(parse_state(&raw))
}

/// Reads the way ChatImport's `ChatState.from_dict` does; anything it would raise on is `None`.
pub fn parse_state(raw: &[u8]) -> Option<ChatState> {
    let text = std::str::from_utf8(raw).ok()?;
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let value: Value = serde_json::from_str(text).ok()?;
    state_from_object(value.as_object()?)
}

fn int_or(data: &Map<String, Value>, key: &str, default: i64) -> Option<i64> {
    data.get(key).map_or(Some(default), lenient_int)
}

fn optional_moment(data: &Map<String, Value>, key: &str) -> Option<Option<UtcSeconds>> {
    match data.get(key) {
        Some(value) if truthy(value) => lenient_date(value).map(Some),
        _ => Some(None),
    }
}

fn state_from_object(data: &Map<String, Value>) -> Option<ChatState> {
    let chat_id = lenient_int(data.get("chat_id")?)?;
    Some(ChatState {
        v: int_or(data, "v", STATE_VERSION)?,
        chat_id,
        title: match data.get("title") {
            Some(value) if truthy(value) => lenient_str(value)?,
            _ => String::new(),
        },
        username: data
            .get("username")
            .and_then(Value::as_str)
            .map(str::to_string),
        phase: lenient_str(data.get("phase")?)?,
        last_id: int_or(data, "last_id", 0)?,
        floor_id: int_or(data, "floor_id", 0)?,
        floor_reason: data
            .get("floor_reason")
            .and_then(Value::as_str)
            .map(str::to_string),
        last_recheck_at: optional_moment(data, "last_recheck_at")?,
        newest_date: optional_moment(data, "newest_date")?,
        backfill: match data.get("backfill") {
            Some(value) if truthy(value) => backfill_from_object(value.as_object()?)?,
            _ => BackfillState::default(),
        },
        chunks: match data.get("chunks") {
            Some(value) if truthy(value) => chunks_from_object(value.as_object()?)?,
            _ => BTreeMap::new(),
        },
        updated_at: lenient_date(data.get("updated_at")?)?,
    })
}

fn backfill_from_object(data: &Map<String, Value>) -> Option<BackfillState> {
    Some(BackfillState {
        done: data.get("done").is_some_and(truthy),
        head_id: int_or(data, "head_id", 0)?,
        oldest_done_id: int_or(data, "oldest_done_id", 0)?,
        started_at: optional_moment(data, "started_at")?,
    })
}

fn chunk_from_object(data: &Map<String, Value>) -> Option<ChunkInfo> {
    let number = |key: &str| lenient_int(data.get(key)?);
    Some(ChunkInfo {
        records: u64::try_from(number("records")?).ok()?,
        first_id: number("first_id")?,
        last_id: number("last_id")?,
        bytes: u64::try_from(number("bytes")?).ok()?,
    })
}

/// Keys that are not part names (`../x`, an absolute path) are dropped: a trim could
/// otherwise reach a file outside the chat folder. A malformed value anywhere still makes
/// the whole state broken, as in ChatImport.
fn chunks_from_object(raw: &Map<String, Value>) -> Option<BTreeMap<String, ChunkInfo>> {
    let mut chunks = BTreeMap::new();
    for (key, value) in raw {
        let info = chunk_from_object(value.as_object()?)?;
        if parse_part_key(key).is_some() {
            chunks.insert(key.clone(), info);
        }
    }
    Some(chunks)
}

fn moment<S: Serializer>(
    value: &UtcSeconds,
    serializer: S,
) -> std::result::Result<S::Ok, S::Error> {
    serializer.collect_str(value)
}

fn optional_moment_out<S: Serializer>(
    value: &Option<UtcSeconds>,
    serializer: S,
) -> std::result::Result<S::Ok, S::Error> {
    match value {
        Some(at) => serializer.collect_str(at),
        None => serializer.serialize_none(),
    }
}

#[derive(Serialize)]
struct ChunkOut {
    records: u64,
    first_id: i64,
    last_id: i64,
    bytes: u64,
}

#[derive(Serialize)]
struct BackfillOut {
    done: bool,
    head_id: i64,
    oldest_done_id: i64,
    #[serde(serialize_with = "optional_moment_out")]
    started_at: Option<UtcSeconds>,
}

#[derive(Serialize)]
struct StateOut<'a> {
    v: i64,
    chat_id: i64,
    title: &'a str,
    username: &'a Option<String>,
    phase: &'a str,
    last_id: i64,
    floor_id: i64,
    floor_reason: &'a Option<String>,
    #[serde(serialize_with = "optional_moment_out")]
    last_recheck_at: Option<UtcSeconds>,
    #[serde(serialize_with = "optional_moment_out")]
    newest_date: Option<UtcSeconds>,
    backfill: BackfillOut,
    chunks: BTreeMap<&'a str, ChunkOut>,
    #[serde(serialize_with = "moment")]
    updated_at: UtcSeconds,
}

/// The bytes of `state.json`: two-space indent, keys in the documented order, chunks sorted,
/// the three line-break characters escaped, a newline at the end.
pub fn state_bytes(state: &ChatState) -> Vec<u8> {
    let out = StateOut {
        v: state.v,
        chat_id: state.chat_id,
        title: &state.title,
        username: &state.username,
        phase: &state.phase,
        last_id: state.last_id,
        floor_id: state.floor_id,
        floor_reason: &state.floor_reason,
        last_recheck_at: state.last_recheck_at,
        newest_date: state.newest_date,
        backfill: BackfillOut {
            done: state.backfill.done,
            head_id: state.backfill.head_id,
            oldest_done_id: state.backfill.oldest_done_id,
            started_at: state.backfill.started_at,
        },
        chunks: state
            .chunks
            .iter()
            .map(|(key, info)| {
                (
                    key.as_str(),
                    ChunkOut {
                        records: info.records,
                        first_id: info.first_id,
                        last_id: info.last_id,
                        bytes: info.bytes,
                    },
                )
            })
            .collect(),
        updated_at: state.updated_at,
    };
    // Cannot fail: plain structs of strings and integers under string keys.
    let json = serde_json::to_string_pretty(&out).expect("the state structs always serialise");
    let mut bytes = escape_line_breaks(&json).into_bytes();
    bytes.push(b'\n');
    bytes
}

pub fn save_state(folder: &Path, state: &ChatState) -> Result<()> {
    fs::create_dir_all(folder).map_err(|error| ChatsError::io("create", folder, error))?;
    atomic_write(&folder.join(STATE_FILE), &state_bytes(state))
}

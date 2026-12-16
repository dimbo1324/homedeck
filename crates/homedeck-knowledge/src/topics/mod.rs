//! Topics (guide §9.9): named sets of words that mark messages, kept in `topics.toml` and
//! evaluated into the index's `topic_hits`.
//!
//! A message is in a topic when its search key holds one of the topic's words or phrases and
//! none of its excluded words, its chat is one the topic names (or the topic names none) and
//! its text is at least `min_len` characters long. Words, phrases and exclusions go through
//! the same search key as the text, so case, accents and "yo" never matter.

mod file;

use std::path::{Path, PathBuf};

use homedeck_chats::textnorm::search_key;

pub use file::TopicsFile;

use crate::hash::fnv64;
use crate::index::ChatChoice;

pub const TOPICS_FILE: &str = "topics.toml";

#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum TopicsError {
    #[error("cannot read {}: {source}", path.display())]
    Read {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    #[error("cannot create {}: {source}", path.display())]
    Create {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    #[error("topics.toml is not valid: {0}")]
    Parse(String),

    #[error("a topic id is written with letters, digits, '-' and '_' only, not {0:?}")]
    BadId(String),

    #[error("two topics have the id {0:?}")]
    Duplicate(String),

    #[error(transparent)]
    Write(#[from] homedeck_chats::ChatsError),
}

/// One topic as written in the file.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TopicDef {
    pub id: String,
    pub title: String,
    pub include: Vec<String>,
    pub phrases: Vec<String>,
    pub exclude: Vec<String>,
    /// Chat ids, `@usernames`, titles or folders; none means every chat.
    pub chats: Vec<String>,
    pub min_len: usize,
}

/// `<settings_dir>/knowledge/topics.toml`.
pub fn topics_path(settings_dir: &Path) -> PathBuf {
    settings_dir.join("knowledge").join(TOPICS_FILE)
}

pub(crate) fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Keys {
    include: Vec<String>,
    phrases: Vec<String>,
    exclude: Vec<String>,
}

fn keys_of(words: &[String]) -> Vec<String> {
    words
        .iter()
        .map(|word| search_key(word))
        .filter(|key| !key.is_empty())
        .collect()
}

/// The topics of a file, ready to judge messages.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TopicSet {
    defs: Vec<TopicDef>,
    keys: Vec<Keys>,
    hash: u64,
}

impl TopicSet {
    pub fn new(defs: Vec<TopicDef>, hash: u64) -> Self {
        let keys = defs
            .iter()
            .map(|def| Keys {
                include: keys_of(&def.include),
                phrases: keys_of(&def.phrases),
                exclude: keys_of(&def.exclude),
            })
            .collect();
        Self { defs, keys, hash }
    }

    /// The topics in `<settings_dir>/knowledge/topics.toml`; no file means no topics.
    pub fn load(settings_dir: &Path) -> Result<Self, TopicsError> {
        let path = topics_path(settings_dir);
        let bytes = match std::fs::read(&path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Vec::new(),
            Err(source) => return Err(TopicsError::Read { path, source }),
        };
        let text = String::from_utf8_lossy(&bytes);
        Ok(Self::new(file::parse(&text)?, fnv64(&bytes)))
    }

    pub fn defs(&self) -> &[TopicDef] {
        &self.defs
    }

    pub fn is_empty(&self) -> bool {
        self.defs.is_empty()
    }

    /// A hash of the file's content: it changes exactly when the file does.
    pub fn content_hash(&self) -> u64 {
        self.hash
    }

    pub(crate) fn uses_chat_selectors(&self) -> bool {
        self.defs.iter().any(|def| !def.chats.is_empty())
    }

    /// The ids of the topics a message belongs to.
    pub(crate) fn matching<'a>(
        &'a self,
        chat: Option<&'a ChatChoice>,
        key: &'a str,
        text_len: usize,
    ) -> impl Iterator<Item = &'a str> + 'a {
        self.defs
            .iter()
            .zip(&self.keys)
            .filter(move |(def, keys)| judge(def, keys, chat, key, text_len))
            .map(|(def, _)| def.id.as_str())
    }
}

fn judge(
    def: &TopicDef,
    keys: &Keys,
    chat: Option<&ChatChoice>,
    key: &str,
    text_len: usize,
) -> bool {
    let contains = |word: &String| key.contains(word.as_str());
    text_len >= def.min_len
        && (def.chats.is_empty()
            || chat.is_some_and(|chat| {
                def.chats
                    .iter()
                    .any(|selector| crate::index::chat_matches(chat, selector))
            }))
        && (keys.include.iter().any(contains) || keys.phrases.iter().any(contains))
        && !keys.exclude.iter().any(contains)
}

#[cfg(test)]
mod tests;

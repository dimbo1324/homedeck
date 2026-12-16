//! What a model may call over the archive (guide §9.12): the sources, a period turned into
//! dates by code, a search, and a message with its neighbours.
//!
//! Everything a call returns goes through [`privacy`] and carries the citation marker of each
//! message, so that the interface can tell a quotation the tools really returned from one the
//! model made up. A model cannot write, delete or send anything from here: the tools only read
//! the index.

mod context_tool;
mod format;
mod notes_tool;
pub mod privacy;
mod search_tool;
pub mod specs;
mod stats_tool;
mod thread_tool;

use std::path::PathBuf;

use homedeck_ai::tools::{ToolBox, ToolContext, ToolOutput, ToolSpec};
use homedeck_chats::UtcSeconds;
use serde_json::{Value, json};

use crate::error::KnowledgeError;
use crate::index::{IndexReader, IndexSource, SearchSources};
use crate::period::{self, PeriodContext};

pub struct KnowledgeToolBox {
    index: PathBuf,
    packs: Vec<IndexSource>,
    notes: Option<PathBuf>,
}

impl KnowledgeToolBox {
    pub fn new(index: impl Into<PathBuf>) -> Self {
        Self {
            index: index.into(),
            packs: Vec::new(),
            notes: None,
        }
    }

    /// Mounted packs to search besides the live archive, each by the index built for it.
    #[must_use]
    pub fn with_packs(mut self, packs: impl IntoIterator<Item = IndexSource>) -> Self {
        self.packs = packs.into_iter().collect();
        self
    }

    /// The `knowledge.sqlite` that `search_notes` reads. Without it there are no notes.
    #[must_use]
    pub fn with_notes(mut self, path: impl Into<PathBuf>) -> Self {
        self.notes = Some(path.into());
        self
    }

    /// The live index and the packs; the live index must open.
    pub(crate) fn sources(&self) -> Result<SearchSources, ToolOutput> {
        self.reader()?;
        Ok(self
            .packs
            .iter()
            .fold(SearchSources::new(&self.index), |sources, pack| {
                sources.with_pack(&pack.id, &pack.path)
            }))
    }

    pub(crate) fn reader(&self) -> Result<IndexReader, ToolOutput> {
        IndexReader::open(&self.index).map_err(|error| match error {
            KnowledgeError::NoIndex => {
                ToolOutput::error("the archive has no search index yet; it is being built")
            }
            _ => ToolOutput::error("the search index cannot be read right now"),
        })
    }

    fn list_sources(&self) -> ToolOutput {
        let reader = match self.reader() {
            Ok(reader) => reader,
            Err(output) => return output,
        };
        let Ok(mut chats) = reader.chats() else {
            return ToolOutput::error("the list of chats cannot be read right now");
        };
        chats.sort_by(|a, b| b.messages.cmp(&a.messages).then(a.title.cmp(&b.title)));
        let mut text = format!("chats: {}\n", chats.len());
        let mut items = Vec::new();
        for chat in &chats {
            let title = privacy::label(&chat.title);
            text.push_str(&format!(
                "- {title} · id {} · {} messages\n",
                chat.chat_id, chat.messages
            ));
            items.push(
                json!({ "chat_id": chat.chat_id, "title": title, "messages": chat.messages }),
            );
        }
        let mut topics = reader.topics().unwrap_or_default();
        let mut pack_items = Vec::new();
        if let Ok(listings) = self.sources().map(|sources| sources.listings()) {
            for listing in listings.unwrap_or_default().into_iter().skip(1) {
                let messages: u64 = listing.chats.iter().map(|chat| chat.messages).sum();
                let id = privacy::label(&listing.id);
                text.push_str(&format!(
                    "pack {id}: {} chats, {messages} messages\n",
                    listing.chats.len()
                ));
                pack_items
                    .push(json!({ "id": id, "chats": listing.chats.len(), "messages": messages }));
            }
        }
        topics.sort_by(|a, b| a.id.cmp(&b.id));
        let mut topic_items = Vec::new();
        if !topics.is_empty() {
            text.push_str(&format!("topics: {}\n", topics.len()));
        }
        for topic in &topics {
            let title = privacy::label(&topic.title);
            text.push_str(&format!(
                "- {} · {title} · {} messages\n",
                topic.id, topic.messages
            ));
            topic_items.push(json!({ "id": topic.id, "title": title, "messages": topic.messages }));
        }
        ToolOutput {
            text,
            structured: Some(json!({ "chats": items, "topics": topic_items, "packs": pack_items })),
            is_error: false,
            citations: Vec::new(),
        }
    }

    fn resolve_period(arguments: &Value, context: &ToolContext) -> ToolOutput {
        let Some(text) = arguments["text"]
            .as_str()
            .map(str::trim)
            .filter(|t| !t.is_empty())
        else {
            return ToolOutput::error("text is required");
        };
        match period::resolve(text, &period_context(context)) {
            Some(resolved) => ToolOutput {
                text: format!(
                    "period: {} ({})\nread as: {}",
                    resolved.label, resolved.time_zone, resolved.source
                ),
                structured: Some(json!({
                    "since": resolved.since.0,
                    "until": resolved.until.0,
                    "label": resolved.label,
                    "time_zone": resolved.time_zone,
                })),
                is_error: false,
                citations: Vec::new(),
            },
            None => ToolOutput::error(
                "that period was not understood; ask the user for dates, or use a form such as \
                 '7d', 'last week' or '2026-11'",
            ),
        }
    }
}

impl ToolBox for KnowledgeToolBox {
    fn specs(&self) -> Vec<ToolSpec> {
        specs::specs()
    }

    fn call(&self, name: &str, arguments: &Value, context: &mut ToolContext) -> ToolOutput {
        match name {
            specs::LIST_SOURCES => self.list_sources(),
            specs::RESOLVE_PERIOD => Self::resolve_period(arguments, context),
            specs::SEARCH_MESSAGES => self.search_messages(arguments, context),
            specs::GET_CONTEXT => self.get_context(arguments, context),
            specs::GET_THREAD => self.get_thread(arguments, context),
            specs::MESSAGE_STATS => self.message_stats(arguments, context),
            specs::SEARCH_NOTES => self.search_notes(arguments, context),
            specs::SAVE_NOTE_DRAFT => self.save_note_draft(arguments, context),
            other => ToolOutput::error(format!("unknown tool {other:?}")),
        }
    }

    fn sources_summary(&self) -> String {
        let Ok(reader) = self.reader() else {
            return "no archive is searchable yet".to_string();
        };
        let Ok(chats) = reader.chats() else {
            return "no archive is searchable yet".to_string();
        };
        if chats.is_empty() {
            return "the archive holds no chats".to_string();
        }
        let total: u64 = chats.iter().map(|chat| chat.messages).sum();
        let titles: Vec<String> = chats
            .iter()
            .take(8)
            .map(|chat| privacy::label(&chat.title))
            .collect();
        let more = chats.len().saturating_sub(8);
        format!(
            "{} chats, {total} messages: {}{}",
            chats.len(),
            titles.join("; "),
            if more > 0 {
                format!("; and {more} more")
            } else {
                String::new()
            }
        )
    }
}

/// A count the model gave, kept within `min..=max`; `default` when it gave none.
pub(crate) fn count_argument(
    arguments: &Value,
    key: &str,
    default: u32,
    min: u32,
    max: u32,
) -> u32 {
    arguments[key]
        .as_u64()
        .map_or(default, |count| u32::try_from(count).unwrap_or(u32::MAX))
        .clamp(min, max)
}

/// The calendar the user lives in: their zone, or this computer's.
pub(crate) fn period_context(context: &ToolContext) -> PeriodContext {
    let now = UtcSeconds(context.now_unix);
    if context.time_zone.trim().is_empty() {
        PeriodContext::in_system_zone(now)
    } else {
        PeriodContext::in_zone(now, context.time_zone.trim())
            .unwrap_or_else(|| PeriodContext::in_system_zone(now))
    }
}

//! Searching the live archive and the mounted packs as one.
//!
//! Every source has an index of its own; a pack's is built by the same writer from the pack's
//! `archive/` folder. The live archive is the first source and the only one that must work: a
//! pack whose index is missing, unreadable or does not know a chat the query names is left out
//! and named in the answer, which is not an error.
//!
//! A message is identified by its chat and message id alone, and a pack keeps the ids the live
//! archive gave, so the same message may be in several sources. Results are merged by that
//! identity and the first source wins, which keeps a citation `[c:<chat_id>:<msg_id>]` to one
//! message whichever source holds it. `get_context` and `get_thread` look in the sources in the
//! same order and answer from the first that knows the message.

use std::path::PathBuf;

use super::reader::{
    Context, IndexReader, MAX_LIMIT, SearchHit, SearchOptions, SearchPage, SearchRequest, Sort,
};
use super::{Thread, TopicInfo};
use crate::error::{KnowledgeError, Result};
use crate::period::PeriodContext;
use crate::stats::{StatsPage, StatsRequest};

pub const LIVE_SOURCE: &str = "live";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IndexSource {
    pub id: String,
    pub path: PathBuf,
}

#[derive(Debug, Clone)]
pub struct SearchSources {
    sources: Vec<IndexSource>,
}

/// What a source with chats and topics says about itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceListing {
    pub id: String,
    pub chats: Vec<super::ChatChoice>,
    pub topics: Vec<TopicInfo>,
}

impl SearchSources {
    pub fn new(live: impl Into<PathBuf>) -> Self {
        Self {
            sources: vec![IndexSource {
                id: LIVE_SOURCE.to_string(),
                path: live.into(),
            }],
        }
    }

    pub fn with_pack(mut self, id: impl Into<String>, index: impl Into<PathBuf>) -> Self {
        self.sources.push(IndexSource {
            id: id.into(),
            path: index.into(),
        });
        self
    }

    pub fn len(&self) -> usize {
        self.sources.len()
    }

    pub fn is_empty(&self) -> bool {
        self.sources.is_empty()
    }

    pub fn live_path(&self) -> &std::path::Path {
        &self.sources[0].path
    }

    /// The readers that can be opened, in order; the ids of those that cannot. The live
    /// source failing is an error.
    fn open(&self) -> Result<(Vec<IndexReader>, Vec<String>)> {
        let mut readers = vec![IndexReader::open(&self.sources[0].path)?];
        let mut skipped = Vec::new();
        for source in &self.sources[1..] {
            match IndexReader::open(&source.path) {
                Ok(reader) => readers.push(reader),
                Err(_) => skipped.push(source.id.clone()),
            }
        }
        Ok((readers, skipped))
    }

    /// The id of the source behind reader number `at`, among the opened ones.
    fn ids(&self, opened: usize, skipped: &[String]) -> Vec<String> {
        self.sources
            .iter()
            .filter(|source| !skipped.contains(&source.id))
            .map(|source| source.id.clone())
            .take(opened)
            .collect()
    }

    /// A query that fails in the live source fails; in a pack it means the pack does not know
    /// something the query names, and the pack contributes nothing.
    fn collect<T>(
        &self,
        mut ask: impl FnMut(&IndexReader) -> Result<T>,
    ) -> Result<(Vec<T>, Vec<String>)> {
        let (readers, mut skipped) = self.open()?;
        let ids = self.ids(readers.len(), &skipped);
        let mut answers = Vec::new();
        for (reader, id) in readers.iter().zip(ids) {
            match ask(reader) {
                Ok(answer) => answers.push(answer),
                Err(error) if answers.is_empty() && id == LIVE_SOURCE => return Err(error),
                Err(KnowledgeError::Query(_) | KnowledgeError::Database(_)) => skipped.push(id),
                Err(error) => return Err(error),
            }
        }
        Ok((answers, skipped))
    }

    pub fn search_with(
        &self,
        request: &SearchRequest<'_>,
        options: &SearchOptions,
        context: &PeriodContext,
    ) -> Result<SearchPage> {
        if self.sources.len() == 1 {
            return IndexReader::open(&self.sources[0].path)?
                .search_with(request, options, context);
        }
        let wide = SearchRequest {
            limit: request.limit.saturating_add(request.offset).min(MAX_LIMIT),
            offset: 0,
            ..request.clone()
        };
        let (pages, skipped) =
            self.collect(|reader| reader.search_with(&wide, options, context))?;
        let mut pages = pages.into_iter();
        let Some(mut first) = pages.next() else {
            return Err(KnowledgeError::NoIndex);
        };
        let mut hits = std::mem::take(&mut first.hits);
        let mut total = first.total;
        let mut exact = first.total_is_exact;
        for page in pages {
            total += page.total;
            exact &= page.total_is_exact;
            first.searched_only_newest = first.searched_only_newest.or(page.searched_only_newest);
            hits.extend(page.hits);
        }
        match request.sort {
            Sort::Oldest => hits.sort_by_key(|hit| (hit.date.0, hit.msg_id, hit.chat_id)),
            Sort::Newest | Sort::Relevance => {
                hits.sort_by_key(|hit| std::cmp::Reverse((hit.date.0, hit.msg_id, hit.chat_id)));
            }
        }
        let before = hits.len();
        let mut seen = std::collections::HashSet::new();
        hits.retain(|hit: &SearchHit| seen.insert((hit.chat_id, hit.msg_id)));
        total = total.saturating_sub((before - hits.len()) as u64);
        first.hits = hits
            .into_iter()
            .skip(request.offset as usize)
            .take(request.limit.min(MAX_LIMIT) as usize)
            .collect();
        first.total = total;
        first.total_is_exact = exact;
        first.skipped_sources = skipped;
        Ok(first)
    }

    /// The message with its neighbours, from the first source that has it.
    pub fn context(
        &self,
        chat: &str,
        msg_id: i64,
        before: u32,
        after: u32,
    ) -> Result<Option<Context>> {
        self.first(|reader| reader.context(chat, msg_id, before, after))
    }

    /// The discussion of a message, from the first source that has it.
    pub fn thread(
        &self,
        chat: &str,
        msg_id: i64,
        limit: u32,
        offset: u32,
    ) -> Result<Option<Thread>> {
        self.first(|reader| reader.thread(chat, msg_id, limit, offset))
    }

    fn first<T>(&self, ask: impl Fn(&IndexReader) -> Result<Option<T>>) -> Result<Option<T>> {
        let (readers, _) = self.open()?;
        for (at, reader) in readers.iter().enumerate() {
            match ask(reader) {
                Ok(Some(found)) => return Ok(Some(found)),
                Ok(None) => {}
                Err(error) if at == 0 => return Err(error),
                Err(_) => {}
            }
        }
        Ok(None)
    }

    /// Counts over every source. A message held by several is counted in each.
    pub fn stats(&self, request: &StatsRequest<'_>, context: &PeriodContext) -> Result<StatsPage> {
        let (pages, _) = self.collect(|reader| reader.stats(request, context))?;
        StatsPage::merge(pages).ok_or(KnowledgeError::NoIndex)
    }

    /// Each source's chats and topics, the live one first.
    pub fn listings(&self) -> Result<Vec<SourceListing>> {
        let (readers, skipped) = self.open()?;
        let ids = self.ids(readers.len(), &skipped);
        readers
            .iter()
            .zip(ids)
            .map(|(reader, id)| {
                Ok(SourceListing {
                    id,
                    chats: reader.chats()?,
                    topics: reader.topics()?,
                })
            })
            .collect()
    }
}

//! Questions to the index. Read-only, next to the one writer.
//!
//! The query's whole meaning is one SQL condition over a row (`query::compile`). The trigram
//! index only narrows down which rows that condition looks at, so a plan can change the speed
//! of an answer and never the answer.

mod plan;
mod select;
mod types;

use std::path::Path;

use homedeck_chats::UtcSeconds;
use homedeck_chats::refs::message_link;
use homedeck_chats::textnorm::fold;
use rusqlite::types::Value;
use rusqlite::{Connection, OptionalExtension, Row, params_from_iter};

use super::schema::open_for_reading;
use crate::error::{KnowledgeError, Result};
use crate::period::PeriodContext;
use crate::query::{Compiled, Query, QueryError, Resolvers, compile};

use plan::without_duplicates;
pub(crate) use plan::{Plan, Source, source};
pub use select::chat_matches;
pub(crate) use select::select_chat;
use select::select_topic;
pub use types::{
    ChatChoice, Context, ContextMessage, IndexStatus, MAX_CONTEXT, MAX_LIMIT, SHORT_SCAN_ROWS,
    SearchHit, SearchOptions, SearchPage, SearchRequest, Sort, TOTAL_CAP,
};

const HIT_COLUMNS: &str = "m.chat_id, m.msg_id, m.date, m.text, m.edited, m.deleted, m.sender_id, \
     m.reply_to, m.media_type, c.title, c.username, c.folder, m.thread_id, m.dup_key";

#[derive(Debug)]
pub struct IndexReader {
    pub(crate) conn: Connection,
}

impl IndexReader {
    /// [`KnowledgeError::NoIndex`] when no pass has built one yet.
    pub fn open(path: &Path) -> Result<Self> {
        let conn = open_for_reading(path)?.ok_or(KnowledgeError::NoIndex)?;
        Ok(Self { conn })
    }

    pub fn search(
        &self,
        request: &SearchRequest<'_>,
        context: &PeriodContext,
    ) -> Result<SearchPage> {
        self.search_with(request, &SearchOptions::default(), context)
    }

    pub fn search_with(
        &self,
        request: &SearchRequest<'_>,
        options: &SearchOptions,
        context: &PeriodContext,
    ) -> Result<SearchPage> {
        let (compiled, plan) = self.prepare(request.text, request.chat, request.period, context)?;
        let mut plan = plan;
        let mut sort = request.sort;
        let source_of = |plan: &Plan| {
            let source = source(plan, &compiled);
            if options.hide_duplicates {
                without_duplicates(source)
            } else {
                source
            }
        };
        if options.hide_duplicates && sort == Sort::Relevance {
            sort = Sort::Newest;
        }
        let total = self.count(&source_of(&plan), TOTAL_CAP)?;
        if !options.hide_duplicates {
            match (&compiled.phrases, sort) {
                (Some(phrases), Sort::Relevance) => plan = Plan::Index(phrases.clone()),
                (None, Sort::Relevance) => sort = Sort::Newest,
                // So many matches that the first page is near the edge of the date index, while
                // sorting all of them would be slow.
                _ if total > TOTAL_CAP && matches!(plan, Plan::Index(_)) => plan = Plan::Scan,
                _ => {}
            }
        }
        let mut hits = self.hits(&source_of(&plan), sort, request)?;
        if options.hide_duplicates {
            for hit in &mut hits {
                hit.also_in_chats = hit
                    .dup_key
                    .map(|key| self.other_chats_with(key, hit.chat_id))
                    .transpose()?;
            }
        }
        Ok(SearchPage {
            hits,
            total: total.min(TOTAL_CAP),
            total_is_exact: total <= TOTAL_CAP,
            searched_only_newest: matches!(plan, Plan::Window).then_some(SHORT_SCAN_ROWS),
            periods: compiled.periods,
            skipped_sources: Vec::new(),
        })
    }

    fn other_chats_with(&self, dup_key: i64, chat_id: i64) -> Result<u64> {
        Ok(self.conn.query_row(
            "SELECT COUNT(DISTINCT chat_id) FROM messages WHERE dup_key = ?1 AND chat_id <> ?2 \
             AND deleted = 0 AND service IS NULL",
            [dup_key, chat_id],
            |row| row.get(0),
        )?)
    }

    /// Parses a query with what comes from outside its text, and chooses how to look for it.
    pub(crate) fn prepare(
        &self,
        text: &str,
        chat: Option<&str>,
        period: Option<&str>,
        context: &PeriodContext,
    ) -> Result<(Compiled, Plan)> {
        let mut query = Query::parse(text)?;
        if let Some(chat) = chat {
            query.restrict("chat", chat);
        }
        if let Some(period) = period {
            query.restrict("period", period);
        }
        if query.is_empty() {
            return Err(QueryError::empty().into());
        }
        let chats = self.chats()?;
        let topics = self.topics()?;
        let compiled = compile(
            &query,
            context,
            &Resolvers {
                chat: &|selector| select_chat(&chats, selector),
                topic: &|name| select_topic(&topics, name),
            },
        )?;
        let range_rows = self.count(
            &Source {
                from: "messages m".to_string(),
                condition: compiled.range.clone(),
                params: compiled.range_params.clone(),
            },
            SHORT_SCAN_ROWS,
        )?;
        let narrow = range_rows <= SHORT_SCAN_ROWS;
        let plan = match (&compiled.phrases, narrow) {
            // The trigram index knows no dates or chats. For a common word it would go through
            // its matches in the whole archive, so the dates lead instead.
            (Some(phrases), false) if compiled.has_range() && self.is_common(phrases)? => {
                Plan::Scan
            }
            (Some(phrases), false) => Plan::Index(phrases.clone()),
            (None, false) if compiled.has_text => Plan::Window,
            _ => Plan::Scan,
        };
        Ok((compiled, plan))
    }

    fn is_common(&self, phrases: &str) -> Result<bool> {
        let matches = self.count(
            &Source {
                from: "fts".to_string(),
                condition: "fts MATCH ?".to_string(),
                params: vec![Value::from(phrases.to_string())],
            },
            TOTAL_CAP,
        )?;
        Ok(matches > TOTAL_CAP)
    }

    /// Counts up to `cap + 1`, so that "more than the cap" costs no more than the cap.
    pub(crate) fn count(&self, source: &Source, cap: u64) -> Result<u64> {
        let sql = format!(
            "SELECT COUNT(*) FROM (SELECT 1 FROM {} WHERE {} LIMIT {})",
            source.from,
            source.condition,
            cap + 1
        );
        Ok(self
            .conn
            .query_row(&sql, params_from_iter(&source.params), |row| row.get(0))?)
    }

    fn hits(
        &self,
        source: &Source,
        sort: Sort,
        request: &SearchRequest<'_>,
    ) -> Result<Vec<SearchHit>> {
        let order = match sort {
            Sort::Newest => "m.date DESC, m.msg_id DESC, m.chat_id DESC",
            Sort::Oldest => "m.date, m.msg_id, m.chat_id",
            Sort::Relevance => "bm25(fts), m.date DESC, m.msg_id DESC, m.chat_id DESC",
        };
        // The page is cut before `chats` is joined, so titles are looked up for its rows only.
        let sql = format!(
            "SELECT {HIT_COLUMNS} FROM (SELECT m.id AS hit, ROW_NUMBER() OVER () AS place FROM \
             (SELECT m.id FROM {} WHERE {} ORDER BY {order} LIMIT {} OFFSET {}) m) page \
             JOIN messages m ON m.id = page.hit JOIN chats c ON c.chat_id = m.chat_id \
             ORDER BY page.place",
            source.from,
            source.condition,
            request.limit.min(MAX_LIMIT),
            request.offset
        );
        let mut statement = self.conn.prepare(&sql)?;
        let rows = statement.query_map(params_from_iter(&source.params), read_hit)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// A message with its neighbours; `None` when the index does not know it.
    pub fn context(
        &self,
        chat: &str,
        msg_id: i64,
        before: u32,
        after: u32,
    ) -> Result<Option<Context>> {
        let chats = self.chats()?;
        let chat_id =
            select_chat(&chats, chat).map_err(|message| QueryError::new(message, None))?;
        let read = |condition: &str, limit: u32| -> Result<Vec<ContextMessage>> {
            let sql = format!(
                "SELECT msg_id, date, text, edited, deleted, sender_id, reply_to FROM messages \
                 WHERE chat_id = ?1 AND msg_id {condition} LIMIT ?3"
            );
            let mut statement = self.conn.prepare(&sql)?;
            let rows = statement.query_map([chat_id, msg_id, i64::from(limit)], |row| {
                let found: i64 = row.get(0)?;
                Ok(ContextMessage {
                    msg_id: found,
                    date: UtcSeconds(row.get(1)?),
                    text: row.get(2)?,
                    edited: row.get(3)?,
                    deleted: row.get(4)?,
                    sender_id: row.get(5)?,
                    reply_to: row.get(6)?,
                    is_target: found == msg_id,
                })
            })?;
            Ok(rows.collect::<rusqlite::Result<_>>()?)
        };
        let target = read("= ?2", 1)?;
        if target.is_empty() {
            return Ok(None);
        }
        let mut messages = read(
            "< ?2 AND service IS NULL ORDER BY msg_id DESC",
            before.min(MAX_CONTEXT),
        )?;
        messages.reverse();
        messages.extend(target);
        messages.extend(read(
            "> ?2 AND service IS NULL ORDER BY msg_id",
            after.min(MAX_CONTEXT),
        )?);
        Ok(Some(Context {
            chat_id,
            chat_title: chats
                .into_iter()
                .find(|chat| chat.chat_id == chat_id)
                .map(|chat| chat.title)
                .unwrap_or_default(),
            messages,
        }))
    }

    /// The newest message of a sender, as `(chat_id, msg_id, date)`: where the interface can
    /// look up the name behind a pseudonym, on this computer only.
    pub fn newest_of_sender(&self, sender_id: i64) -> Result<Option<(i64, i64, UtcSeconds)>> {
        Ok(self
            .conn
            .prepare_cached(
                "SELECT chat_id, msg_id, date FROM messages WHERE sender_id = ?1 \
                 ORDER BY date DESC LIMIT 1",
            )?
            .query_row([sender_id], |row| {
                Ok((row.get(0)?, row.get(1)?, UtcSeconds(row.get(2)?)))
            })
            .optional()?)
    }

    /// Every chat of the index, by title.
    pub fn chats(&self) -> Result<Vec<ChatChoice>> {
        let mut statement = self
            .conn
            .prepare_cached("SELECT chat_id, title, username, folder, messages FROM chats")?;
        let rows = statement.query_map([], |row| {
            let title: String = row.get(1)?;
            let folder: String = row.get(3)?;
            Ok(ChatChoice {
                chat_id: row.get(0)?,
                title: if title.is_empty() {
                    folder.clone()
                } else {
                    title
                },
                username: row.get(2)?,
                folder,
                messages: row.get(4)?,
            })
        })?;
        let mut chats: Vec<ChatChoice> = rows.collect::<rusqlite::Result<_>>()?;
        chats.sort_by_key(|chat| (fold(&chat.title), chat.chat_id));
        Ok(chats)
    }

    pub fn status(&self) -> Result<IndexStatus> {
        let meta = |key: &str| -> Result<Option<String>> {
            Ok(self
                .conn
                .query_row("SELECT value FROM meta WHERE key = ?1", [key], |row| {
                    row.get(0)
                })
                .optional()?)
        };
        let indexed =
            self.conn
                .query_row("SELECT COALESCE(SUM(messages), 0) FROM chats", [], |row| {
                    row.get(0)
                })?;
        Ok(IndexStatus {
            ready: meta("state")?.as_deref() == Some("ready"),
            indexed,
            total: meta("total")?
                .and_then(|total| total.parse().ok())
                .unwrap_or(indexed),
            updated_at: meta("updated_at")?.and_then(|text| UtcSeconds::parse(&text)),
        })
    }
}

fn read_hit(row: &Row<'_>) -> rusqlite::Result<SearchHit> {
    let (chat_id, msg_id) = (row.get(0)?, row.get(1)?);
    let (title, username, folder): (String, Option<String>, String) =
        (row.get(9)?, row.get(10)?, row.get(11)?);
    Ok(SearchHit {
        chat_id,
        chat_title: if title.is_empty() { folder } else { title },
        msg_id,
        date: UtcSeconds(row.get(2)?),
        text: row.get(3)?,
        edited: row.get(4)?,
        deleted: row.get(5)?,
        sender_id: row.get(6)?,
        reply_to: row.get(7)?,
        media_type: row.get(8)?,
        link: message_link(chat_id, username.as_deref(), msg_id),
        thread_id: row.get(12)?,
        dup_key: row.get(13)?,
        also_in_chats: None,
    })
}

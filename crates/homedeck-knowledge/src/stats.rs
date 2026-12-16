//! Counts over the index (guide §9.8): messages by day, week, chat or topic for a query and a
//! period, and the busiest discussions. Plain `GROUP BY` over the same rows a search looks at,
//! with the same plan, so a short word is counted in the newest messages only and says so.

use std::collections::BTreeMap;

use homedeck_chats::UtcSeconds;
use jiff::civil::Date;
use jiff::{Span, Timestamp};
use rusqlite::params_from_iter;

use crate::error::Result;
use crate::index::{IndexReader, Plan, SHORT_SCAN_ROWS, Source, source};
use crate::period::PeriodContext;

/// Chats, topics and threads in one answer.
pub const MAX_BUCKETS: u32 = 100;
/// Days or weeks in one answer; the newest are kept.
pub const MAX_TIME_BUCKETS: usize = 400;
/// Counted by the quarter hour, so that a day boundary in any time zone, half-hour ones
/// included, falls between two slots and the zone is applied once per slot.
const SLOT_SECONDS: i64 = 15 * 60;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum GroupBy {
    #[default]
    Day,
    Week,
    Chat,
    Topic,
    /// The discussions with the most messages.
    Thread,
}

#[derive(Debug, Clone)]
pub struct StatsRequest<'a> {
    pub text: &'a str,
    pub chat: Option<&'a str>,
    pub period: Option<&'a str>,
    pub group_by: GroupBy,
    pub limit: u32,
}

impl<'a> StatsRequest<'a> {
    pub fn new(text: &'a str) -> Self {
        Self {
            text,
            chat: None,
            period: None,
            group_by: GroupBy::Day,
            limit: 20,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bucket {
    /// A day or the Monday of a week as `2026-12-07`, a chat id, or a topic id.
    pub key: String,
    /// What to show: the same date, a chat's title or a topic's title.
    pub label: String,
    pub count: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThreadActivity {
    pub chat_id: i64,
    pub chat_title: String,
    /// The `msg_id` of the earliest message of the discussion, which may lie before the period.
    pub thread_id: i64,
    /// Messages of the discussion that the query and the period reach.
    pub messages: u64,
    pub first: UtcSeconds,
    pub last: UtcSeconds,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatsPage {
    pub group_by: GroupBy,
    pub total: u64,
    pub buckets: Vec<Bucket>,
    pub threads: Vec<ThreadActivity>,
    /// Older days or weeks were left out.
    pub truncated: bool,
    pub searched_only_newest: Option<u64>,
    pub periods: Vec<String>,
}

impl IndexReader {
    pub fn stats(&self, request: &StatsRequest<'_>, context: &PeriodContext) -> Result<StatsPage> {
        let (compiled, plan) = self.prepare(request.text, request.chat, request.period, context)?;
        let source = source(&plan, &compiled);
        let limit = request.limit.clamp(1, MAX_BUCKETS);
        let total = self.scalar(&source)?;
        let mut page = StatsPage {
            group_by: request.group_by,
            total,
            buckets: Vec::new(),
            threads: Vec::new(),
            truncated: false,
            searched_only_newest: matches!(plan, Plan::Window).then_some(SHORT_SCAN_ROWS),
            periods: compiled.periods,
        };
        match request.group_by {
            GroupBy::Day | GroupBy::Week => {
                let mut buckets = self.by_time(&source, context, request.group_by)?;
                page.truncated = buckets.len() > MAX_TIME_BUCKETS;
                buckets.drain(..buckets.len().saturating_sub(MAX_TIME_BUCKETS));
                page.buckets = buckets;
            }
            GroupBy::Chat => page.buckets = self.by_chat(&source, limit)?,
            GroupBy::Topic => page.buckets = self.by_topic(&source, limit)?,
            GroupBy::Thread => page.threads = self.busiest_threads(&source, limit)?,
        }
        Ok(page)
    }

    fn scalar(&self, source: &Source) -> Result<u64> {
        let sql = format!(
            "SELECT COUNT(*) FROM {} WHERE {}",
            source.from, source.condition
        );
        Ok(self
            .conn
            .query_row(&sql, params_from_iter(&source.params), |row| row.get(0))?)
    }

    fn by_time(
        &self,
        source: &Source,
        context: &PeriodContext,
        group_by: GroupBy,
    ) -> Result<Vec<Bucket>> {
        let sql = format!(
            "SELECT m.date / {SLOT_SECONDS}, COUNT(*) FROM {} WHERE {} GROUP BY 1",
            source.from, source.condition
        );
        let mut statement = self.conn.prepare(&sql)?;
        let rows = statement.query_map(params_from_iter(&source.params), |row| {
            Ok((row.get::<_, i64>(0)?, row.get::<_, u64>(1)?))
        })?;
        let mut counts: BTreeMap<Date, u64> = BTreeMap::new();
        for row in rows {
            let (slot, count) = row?;
            let Ok(moment) = Timestamp::from_second(slot * SLOT_SECONDS) else {
                continue;
            };
            let day = moment.to_zoned(context.zone.clone()).date();
            let key = match group_by {
                GroupBy::Week => {
                    let into = day.weekday().since(context.week_starts_on);
                    day.checked_sub(Span::new().days(into)).unwrap_or(day)
                }
                _ => day,
            };
            *counts.entry(key).or_default() += count;
        }
        Ok(counts
            .into_iter()
            .map(|(day, count)| Bucket {
                key: day.to_string(),
                label: day.to_string(),
                count,
            })
            .collect())
    }

    fn by_chat(&self, source: &Source, limit: u32) -> Result<Vec<Bucket>> {
        let sql = format!(
            "SELECT m.chat_id, COUNT(*) AS n FROM {} WHERE {} GROUP BY m.chat_id \
             ORDER BY n DESC, m.chat_id LIMIT {limit}",
            source.from, source.condition
        );
        let mut statement = self.conn.prepare(&sql)?;
        let rows = statement.query_map(params_from_iter(&source.params), |row| {
            Ok((row.get::<_, i64>(0)?, row.get::<_, u64>(1)?))
        })?;
        let found: Vec<(i64, u64)> = rows.collect::<rusqlite::Result<_>>()?;
        let chats = self.chats()?;
        Ok(found
            .into_iter()
            .map(|(chat_id, count)| Bucket {
                key: chat_id.to_string(),
                label: chats
                    .iter()
                    .find(|chat| chat.chat_id == chat_id)
                    .map_or_else(|| chat_id.to_string(), |chat| chat.title.clone()),
                count,
            })
            .collect())
    }

    fn by_topic(&self, source: &Source, limit: u32) -> Result<Vec<Bucket>> {
        let sql = format!(
            "SELECT t.topic, COUNT(*) AS n FROM {} JOIN topic_hits t ON t.message_id = m.id \
             WHERE {} GROUP BY t.topic ORDER BY n DESC, t.topic LIMIT {limit}",
            source.from, source.condition
        );
        let mut statement = self.conn.prepare(&sql)?;
        let rows = statement.query_map(params_from_iter(&source.params), |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, u64>(1)?))
        })?;
        let found: Vec<(String, u64)> = rows.collect::<rusqlite::Result<_>>()?;
        let topics = self.topic_list()?;
        Ok(found
            .into_iter()
            .map(|(id, count)| Bucket {
                label: topics
                    .iter()
                    .find(|topic| topic.id == id)
                    .map_or_else(|| id.clone(), |topic| topic.title.clone()),
                key: id,
                count,
            })
            .collect())
    }

    fn busiest_threads(&self, source: &Source, limit: u32) -> Result<Vec<ThreadActivity>> {
        let sql = format!(
            "SELECT m.chat_id, m.thread_id, COUNT(*) AS n, MIN(m.date), MAX(m.date) FROM {} \
             WHERE ({}) AND m.thread_id IS NOT NULL GROUP BY m.chat_id, m.thread_id \
             HAVING n > 1 ORDER BY n DESC, m.chat_id, m.thread_id LIMIT {limit}",
            source.from, source.condition
        );
        let mut statement = self.conn.prepare(&sql)?;
        let rows = statement.query_map(params_from_iter(&source.params), |row| {
            Ok(ThreadActivity {
                chat_id: row.get(0)?,
                chat_title: String::new(),
                thread_id: row.get(1)?,
                messages: row.get(2)?,
                first: UtcSeconds(row.get(3)?),
                last: UtcSeconds(row.get(4)?),
            })
        })?;
        let mut threads: Vec<ThreadActivity> = rows.collect::<rusqlite::Result<_>>()?;
        let chats = self.chats()?;
        for thread in &mut threads {
            thread.chat_title = chats
                .iter()
                .find(|chat| chat.chat_id == thread.chat_id)
                .map(|chat| chat.title.clone())
                .unwrap_or_default();
        }
        Ok(threads)
    }
}

impl StatsPage {
    /// One answer from the answers of several sources: counts of one key add up, and what was
    /// kept is bounded as in a single answer. Days and weeks stay in date order, the rest by
    /// count.
    pub fn merge(pages: Vec<StatsPage>) -> Option<StatsPage> {
        let mut pages = pages.into_iter();
        let mut merged = pages.next()?;
        for page in pages {
            merged.total += page.total;
            merged.truncated |= page.truncated;
            merged.searched_only_newest = merged.searched_only_newest.or(page.searched_only_newest);
            for bucket in page.buckets {
                match merged
                    .buckets
                    .iter_mut()
                    .find(|known| known.key == bucket.key)
                {
                    Some(known) => known.count += bucket.count,
                    None => merged.buckets.push(bucket),
                }
            }
            merged.threads.extend(page.threads);
        }
        match merged.group_by {
            GroupBy::Day | GroupBy::Week => {
                merged.buckets.sort_by(|a, b| a.key.cmp(&b.key));
                let extra = merged.buckets.len().saturating_sub(MAX_TIME_BUCKETS);
                merged.truncated |= extra > 0;
                merged.buckets.drain(..extra);
            }
            _ => {
                merged
                    .buckets
                    .sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.key.cmp(&b.key)));
                merged.buckets.truncate(MAX_BUCKETS as usize);
            }
        }
        merged.threads.sort_by(|a, b| {
            b.messages
                .cmp(&a.messages)
                .then_with(|| (a.chat_id, a.thread_id).cmp(&(b.chat_id, b.thread_id)))
        });
        merged.threads.truncate(MAX_BUCKETS as usize);
        Some(merged)
    }
}

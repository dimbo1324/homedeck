use crate::period::ResolvedPeriod;
use crate::topics::valid_id as valid_topic_id;
use homedeck_ai::tools::{PeriodPolicy, ToolContext, ToolOutput};
use serde_json::{Value, json};

use super::format::{Line, Rendered, local_time, render, tokens};
use super::period_context;
use super::{KnowledgeToolBox, count_argument};
use crate::index::{SearchHit, SearchOptions, SearchRequest, Sort};
use crate::period;

const DEFAULT_LIMIT: u32 = 20;
const MAX_LIMIT: u32 = 50;
/// How far into the matches a model may page.
const MAX_OFFSET: u32 = 10_000;
const MAX_CHATS: usize = 20;
const MAX_TOPICS: usize = 10;
pub(super) const HIDE_DUPLICATES_BY_DEFAULT: bool = true;

pub(crate) fn period_required() -> ToolOutput {
    ToolOutput::error(
        "period_required: say which period to search. Ask the user, and offer the last 24 hours, \
         the last 7 days or the last 30 days.",
    )
}

pub(super) struct PeriodChoice {
    pub text: String,
    pub defaulted: bool,
    pub resolved: ResolvedPeriod,
}

/// The period of a call: the one pinned by the user, the one the model asked for, or the
/// default when the policy allows it.
pub(super) fn choose_period(
    arguments: &Value,
    context: &ToolContext,
) -> Result<PeriodChoice, ToolOutput> {
    let asked = arguments["period"]
        .as_str()
        .map(str::trim)
        .filter(|text| !text.is_empty());
    let (text, defaulted) = match (&context.pinned_period, asked) {
        (Some(pinned), _) => (pinned.clone(), false),
        (None, Some(text)) => (text.to_string(), false),
        (None, None) => match context.period_policy {
            PeriodPolicy::Ask => return Err(period_required()),
            PeriodPolicy::Default => (context.default_period.clone(), true),
        },
    };
    let Some(resolved) = period::resolve(&text, &period_context(context)) else {
        return Err(ToolOutput::error(
            "that period was not understood; ask the user for dates, or use a form such as \
             '7d', 'last week' or '2026-11'",
        ));
    };
    Ok(PeriodChoice {
        text,
        defaulted,
        resolved,
    })
}

/// The chat names a call lists, at most [`MAX_CHATS`].
pub(super) fn chats_of(arguments: &Value) -> Vec<&str> {
    arguments["chats"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .take(MAX_CHATS)
        .collect()
}

/// `None` for no chat at all, or one entry per chat asked for.
pub(super) fn selectors<'a>(chats: &[&'a str]) -> Vec<Option<&'a str>> {
    if chats.is_empty() {
        vec![None]
    } else {
        chats.iter().map(|chat| Some(*chat)).collect()
    }
}

/// `query` narrowed to the topics asked for; topic ids are plain words, never syntax.
pub(super) fn with_topics(query: &str, arguments: &Value) -> Result<String, ToolOutput> {
    let topics: Vec<&str> = arguments["topics"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(str::trim)
        .filter(|topic| !topic.is_empty())
        .take(MAX_TOPICS)
        .collect();
    if topics.is_empty() {
        return Ok(query.to_string());
    }
    if topics.iter().any(|topic| !valid_topic_id(topic)) {
        return Err(ToolOutput::error(
            "topics are ids as listed by list_sources: letters, digits, '-' and '_'",
        ));
    }
    let any_of: Vec<String> = topics
        .iter()
        .map(|topic| format!("topic:{topic}"))
        .collect();
    let filter = format!("({})", any_of.join(" OR "));
    Ok(if query.is_empty() {
        filter
    } else {
        format!("({query}) {filter}")
    })
}

impl KnowledgeToolBox {
    pub(super) fn search_messages(
        &self,
        arguments: &Value,
        context: &mut ToolContext,
    ) -> ToolOutput {
        let query = arguments["query"].as_str().unwrap_or("").trim().to_string();
        let query = match with_topics(&query, arguments) {
            Ok(query) => query,
            Err(output) => return output,
        };
        let PeriodChoice {
            text: period_text,
            defaulted,
            resolved,
        } = match choose_period(arguments, context) {
            Ok(choice) => choice,
            Err(output) => return output,
        };
        let sort = match arguments["sort"].as_str() {
            Some("oldest") => Sort::Oldest,
            Some("relevance") => Sort::Relevance,
            _ => Sort::Newest,
        };
        let limit = count_argument(arguments, "limit", DEFAULT_LIMIT, 1, MAX_LIMIT)
            .min(context.privacy.max_results_per_call);
        let offset = count_argument(arguments, "offset", 0, 0, MAX_OFFSET);
        let chats = chats_of(arguments);
        let options = SearchOptions {
            hide_duplicates: arguments["hide_duplicates"]
                .as_bool()
                .unwrap_or(HIDE_DUPLICATES_BY_DEFAULT),
        };
        let sources = match self.sources() {
            Ok(sources) => sources,
            Err(output) => return output,
        };
        let mut skipped: Vec<String> = Vec::new();
        let pctx = period_context(context);
        let selectors = selectors(&chats);
        let single = selectors.len() == 1;
        let mut hits: Vec<SearchHit> = Vec::new();
        let mut total = 0u64;
        let mut exact = true;
        for chat in selectors {
            let mut request = SearchRequest::new(&query);
            request.chat = chat;
            request.period = Some(&period_text);
            request.sort = sort;
            request.limit = if single { limit } else { limit + offset };
            request.offset = if single { offset } else { 0 };
            match sources.search_with(&request, &options, &pctx) {
                Ok(page) => {
                    total += page.total;
                    skipped.extend(page.skipped_sources);
                    exact &= page.total_is_exact;
                    hits.extend(page.hits);
                }
                Err(error) => return ToolOutput::error(format!("the search failed: {error}")),
            }
        }
        if !single {
            if options.hide_duplicates {
                let before = hits.len();
                hits = earliest_of_each_copy(hits);
                total = total.saturating_sub((before - hits.len()) as u64);
            }
            hits.sort_by(|a, b| match sort {
                Sort::Oldest => a.date.0.cmp(&b.date.0),
                _ => b.date.0.cmp(&a.date.0),
            });
            hits = hits
                .into_iter()
                .skip(offset as usize)
                .take(limit as usize)
                .collect();
        }

        let mut header = String::new();
        if defaulted {
            header.push_str(&format!(
                "period defaulted to {period_text}; tell the user so\n"
            ));
        }
        header.push_str(&format!(
            "period: {} ({})\n",
            resolved.label, resolved.time_zone
        ));
        skipped.sort();
        skipped.dedup();
        if !skipped.is_empty() {
            header.push_str(&format!(
                "packs not searched: {}\n",
                skipped
                    .iter()
                    .map(|id| super::privacy::label(id))
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        }
        let mut body = String::new();
        let mut items = Vec::new();
        let mut citations = Vec::new();
        let mut spent = tokens(&header) + 24;
        for hit in &hits {
            let Rendered { text, item, source } = render(
                &Line {
                    chat_id: hit.chat_id,
                    msg_id: hit.msg_id,
                    chat_title: Some(&hit.chat_title),
                    date: hit.date.0,
                    sender_id: hit.sender_id,
                    reply_to: hit.reply_to,
                    text: &hit.text,
                    deleted: hit.deleted,
                    edited: hit.edited,
                    marked: false,
                    thread: hit.thread_id,
                    also_in_chats: hit.also_in_chats,
                },
                context,
            );
            let cost = tokens(&text);
            if !items.is_empty() && spent + cost > context.output_tokens {
                break;
            }
            spent += cost;
            body.push_str(&text);
            items.push(item);
            citations.push(source);
        }
        let shown = items.len() as u64;
        header.push_str(&format!(
            "total: {total}{}, shown: {shown} (offset {offset}), sort: {}\n",
            if exact { "" } else { "+" },
            match sort {
                Sort::Newest => "newest",
                Sort::Oldest => "oldest",
                Sort::Relevance => "relevance",
            }
        ));
        let mut text = header + &body;
        let next = u64::from(offset) + shown;
        if total > next && shown > 0 {
            text.push_str(&format!("more: offset={next}\n"));
        }
        if shown == 0 {
            text.push_str("no messages matched\n");
        }
        ToolOutput {
            text,
            structured: Some(json!({
                "period": {
                    "label": resolved.label,
                    "time_zone": resolved.time_zone,
                    "since": local_time(context, resolved.since.0),
                    "until": local_time(context, resolved.until.0),
                    "defaulted": defaulted,
                },
                "total": total,
                "shown": shown,
                "hits": items,
            })),
            is_error: false,
            citations,
        }
    }
}

/// Of hits with one fingerprint, only the earliest, with the other chats' copies counted
/// from what was found.
fn earliest_of_each_copy(mut hits: Vec<SearchHit>) -> Vec<SearchHit> {
    hits.sort_by_key(|hit| (hit.date.0, hit.chat_id, hit.msg_id));
    let mut seen = std::collections::HashSet::new();
    hits.retain(|hit| hit.dup_key.is_none_or(|key| seen.insert(key)));
    hits
}

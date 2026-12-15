use homedeck_ai::tools::{PeriodPolicy, ToolContext, ToolOutput};
use serde_json::{Value, json};

use super::KnowledgeToolBox;
use super::format::{Line, Rendered, local_time, render, tokens};
use super::period_context;
use crate::index::{SearchHit, SearchRequest, Sort};
use crate::period;

const MAX_LIMIT: u64 = 50;
const MAX_CHATS: usize = 20;

pub(crate) fn period_required() -> ToolOutput {
    ToolOutput::error(
        "period_required: say which period to search. Ask the user, and offer the last 24 hours, \
         the last 7 days or the last 30 days.",
    )
}

impl KnowledgeToolBox {
    pub(super) fn search_messages(
        &self,
        arguments: &Value,
        context: &mut ToolContext,
    ) -> ToolOutput {
        let query = arguments["query"].as_str().unwrap_or("").trim().to_string();
        let asked = arguments["period"]
            .as_str()
            .map(str::trim)
            .filter(|text| !text.is_empty());
        let (period_text, defaulted) = match (&context.pinned_period, asked) {
            (Some(pinned), _) => (pinned.clone(), false),
            (None, Some(text)) => (text.to_string(), false),
            (None, None) => match context.period_policy {
                PeriodPolicy::Ask => return period_required(),
                PeriodPolicy::Default => (context.default_period.clone(), true),
            },
        };
        let Some(resolved) = period::resolve(&period_text, &period_context(context)) else {
            return ToolOutput::error(
                "that period was not understood; ask the user for dates, or use a form such as \
                 '7d', 'last week' or '2026-11'",
            );
        };
        let sort = match arguments["sort"].as_str() {
            Some("oldest") => Sort::Oldest,
            Some("relevance") => Sort::Relevance,
            _ => Sort::Newest,
        };
        let limit = arguments["limit"]
            .as_u64()
            .unwrap_or(20)
            .clamp(1, MAX_LIMIT)
            .min(u64::from(context.privacy.max_results_per_call)) as u32;
        let offset = arguments["offset"].as_u64().unwrap_or(0).min(10_000) as u32;
        let chats: Vec<&str> = arguments["chats"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .take(MAX_CHATS)
            .collect();
        let reader = match self.reader() {
            Ok(reader) => reader,
            Err(output) => return output,
        };
        let pctx = period_context(context);
        let selectors: Vec<Option<&str>> = if chats.is_empty() {
            vec![None]
        } else {
            chats.iter().map(|chat| Some(*chat)).collect()
        };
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
            match reader.search(&request, &pctx) {
                Ok(page) => {
                    total += page.total;
                    exact &= page.total_is_exact;
                    hits.extend(page.hits);
                }
                Err(error) => return ToolOutput::error(format!("the search failed: {error}")),
            }
        }
        if !single {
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

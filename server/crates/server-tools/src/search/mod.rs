//! Hybrid search (spec §6.7): keywords, near-spellings and meaning, each a ranked list under the
//! same filters, merged by Reciprocal Rank Fusion, with copies hidden and snippets lit.

mod cache;
mod dupes;
pub(crate) mod filters;
mod fuse;
mod lists;

use std::time::Instant;

use knowledge_core::period::Period;
use knowledge_core::text::{search_key, snippet};
use serde_json::{Value, json};
use server_common::api::{ResolvedPeriodView, SearchHit};
use server_common::logging::note;
use server_common::process;
use server_common::time::display;

use crate::context::{Access, SourceInfo, ToolContext};
use crate::embed::embed_query;
use crate::error::{Result, ToolError};
use crate::observed::observed;
use crate::privacy;
use crate::render::{MessageRow, fetch_messages};
use cache::CachedPage;
use dupes::{Collapsed, Groups};
use filters::{Built, FilterSpec};
use fuse::{Candidate, Fused, rrf};
use lists::{LIST_LIMIT, Order};

const SNIPPET_LENGTH: usize = 400;
const SENDER_FIELD: &str = "_sender";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Sort {
    Relevance,
    Newest,
    Oldest,
}

impl Sort {
    pub(crate) fn parse(text: Option<&str>) -> Result<Self> {
        match text.map(|text| text.trim().to_ascii_lowercase()).as_deref() {
            None | Some("") | Some("relevance") => Ok(Self::Relevance),
            Some("newest") => Ok(Self::Newest),
            Some("oldest") => Ok(Self::Oldest),
            Some(_) => Err(ToolError::invalid("`sort` is relevance, newest or oldest")),
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Relevance => "relevance",
            Self::Newest => "newest",
            Self::Oldest => "oldest",
        }
    }
}

pub(crate) struct SearchParams {
    pub query: String,
    pub period: Option<Period>,
    pub access: Access,
    pub types: Vec<String>,
    pub hide_duplicates: bool,
    pub sort: Sort,
    pub limit: usize,
    pub offset: usize,
}

pub(crate) struct SearchResult {
    pub value: Value,
    pub sources: Vec<SourceInfo>,
    pub chats: Vec<i64>,
}

struct Entry {
    fused: Fused,
    copies: i64,
    copy_chats: i64,
}

pub(crate) async fn hybrid(ctx: &ToolContext, params: SearchParams) -> Result<SearchResult> {
    observed(process!(debug, "search.hybrid"), search(ctx, params)).await
}

async fn search(ctx: &ToolContext, params: SearchParams) -> Result<SearchResult> {
    let started = Instant::now();
    let built = filters::build(
        ctx,
        FilterSpec {
            query: &params.query,
            period: params.period.as_ref(),
            access: &params.access,
            types: &params.types,
        },
    )
    .await?;
    let key = cache::key_of(&json!({
        "kind": "hybrid",
        "query": params.query.trim(),
        "period": params.period.as_ref().map(|p| [p.from.as_second(), p.to.as_second()]),
        "access": params.access.ids(),
        "types": params.types,
        "hide": params.hide_duplicates,
        "sort": params.sort.name(),
        "limit": params.limit,
        "offset": params.offset,
    }));
    if let Some(page) = cache::get(&ctx.env, &key).await {
        note("cached", true);
        note("hits", page.sources.len());
        return Ok(from_cache(ctx, page));
    }
    note("cached", false);

    let pool = &ctx.env.pool;
    let mut notes = Vec::new();
    let ranking = built.rank_query();
    let semantic = built.semantic_text();
    let order = match (built.has_text, params.sort) {
        (true, Sort::Relevance) => Order::Rank(&ranking),
        (_, Sort::Oldest) => Order::Oldest,
        _ => Order::Newest,
    };
    let use_trigram = built.has_text && semantic.chars().count() >= 3;
    let use_vector = built.has_text && !semantic.trim().is_empty();

    let keyword_list = lists::keyword(pool, &built.strict, order, LIST_LIMIT);
    let trigram_list = async {
        if use_trigram {
            lists::trigram(pool, &built.relaxed, &semantic)
                .await
                .map(Some)
        } else {
            Ok(None)
        }
    };
    let vector_list = async {
        if !use_vector {
            return Ok(None);
        }
        let vector = embed_query(&ctx.env.bus, &semantic).await?;
        lists::vector(pool, &built.relaxed, &vector).await.map(Some)
    };
    let (keyword, trigram, vector) = tokio::join!(keyword_list, trigram_list, vector_list);
    let keyword = keyword?;
    let trigram = trigram.unwrap_or_else(|error| {
        tracing::warn!(%error, "the trigram list failed");
        notes.push("fuzzy matching was unavailable; results are exact keyword matches".to_string());
        None
    });
    let vector = vector.unwrap_or_else(|error| {
        tracing::warn!(%error, "the vector list failed");
        notes.push(
            "semantic search was unavailable (the embedding service is not answering); \
             results are keyword matches only"
                .to_string(),
        );
        None
    });
    note("keyword", keyword.len());
    note("trigram", trigram.as_ref().map_or(0, |list| list.len()));
    note("vector", vector.as_ref().map_or(0, |list| list.len()));
    let degraded = !notes.is_empty();
    note("degraded", degraded);

    let complete = keyword.len() < LIST_LIMIT as usize && trigram.is_none() && vector.is_none();
    let empty: Vec<Candidate> = Vec::new();
    let fused = rrf(
        &[
            &keyword,
            trigram.as_deref().unwrap_or(&empty),
            vector.as_deref().unwrap_or(&empty),
        ],
        ctx.env.config.search.rrf_k,
    );
    let fused = resort(fused, built.has_text, params.sort);
    let entries = group(ctx, fused, params.hide_duplicates).await?;
    let total = complete.then_some(entries.len());
    let (hits, sources) = present(ctx, entries, &built, params.limit, params.offset).await?;

    note("hits", hits.len());
    let value = page_json(hits, total, params.period.as_ref(), &built, notes, started);
    let page = CachedPage {
        chats: sources.iter().map(|source| source.chat_id).collect(),
        value,
        sources,
    };
    if !degraded {
        cache::put(&ctx.env, &key, &page).await;
    }
    Ok(from_cache(ctx, page))
}

/// Only the nearest by meaning (spec `semantic_search`). Without the embedding service there
/// is nothing to fall back on, so that is an error the caller can read.
pub(crate) async fn semantic(
    ctx: &ToolContext,
    question: &str,
    period: Option<Period>,
    access: Access,
    limit: usize,
) -> Result<SearchResult> {
    observed(
        process!(debug, "search.semantic"),
        nearest(ctx, question, period, access, limit),
    )
    .await
}

async fn nearest(
    ctx: &ToolContext,
    question: &str,
    period: Option<Period>,
    access: Access,
    limit: usize,
) -> Result<SearchResult> {
    let started = Instant::now();
    let built = filters::build(
        ctx,
        FilterSpec {
            query: "",
            period: period.as_ref(),
            access: &access,
            types: &[],
        },
    )
    .await?;
    let vector = embed_query(&ctx.env.bus, question).await.map_err(|_| {
        ToolError::unavailable(
            "semantic search is unavailable because the embedding service is not answering; \
             use search_messages",
        )
    })?;
    let list = lists::vector(&ctx.env.pool, &built.relaxed, &vector).await?;
    note("vector", list.len());
    let fused = rrf(&[&list], ctx.env.config.search.rrf_k);
    let entries = group(ctx, fused, true).await?;
    let (hits, sources) = present(ctx, entries, &built, limit, 0).await?;
    note("hits", hits.len());
    let value = page_json(hits, None, period.as_ref(), &built, Vec::new(), started);
    Ok(from_cache(
        ctx,
        CachedPage {
            chats: sources.iter().map(|source| source.chat_id).collect(),
            value,
            sources,
        },
    ))
}

fn resort(mut fused: Vec<Fused>, has_text: bool, sort: Sort) -> Vec<Fused> {
    if has_text {
        match sort {
            Sort::Relevance => {}
            Sort::Newest => fused.sort_by_key(|item| std::cmp::Reverse(item.date)),
            Sort::Oldest => fused.sort_by_key(|item| item.date),
        }
    }
    fused
}

async fn group(ctx: &ToolContext, fused: Vec<Fused>, hide: bool) -> Result<Vec<Entry>> {
    if !hide || fused.is_empty() {
        return Ok(fused
            .into_iter()
            .map(|fused| Entry {
                fused,
                copies: 0,
                copy_chats: 0,
            })
            .collect());
    }
    let groups: Groups = dupes::load(&ctx.env.pool, &fused).await?;
    let collapsed: Vec<Collapsed> = dupes::collapse(fused, &groups);
    Ok(collapsed
        .into_iter()
        .map(|entry| {
            let (copies, copy_chats) = dupes::copy_counts(&entry, &groups);
            Entry {
                fused: entry.fused,
                copies,
                copy_chats,
            }
        })
        .collect())
}

fn pick_body<'a>(row: &'a MessageRow, needles: &[String]) -> &'a str {
    let text = row.text.as_deref().unwrap_or("");
    let aux = row.aux_text.as_deref().unwrap_or("");
    if text.trim().is_empty() {
        return aux;
    }
    if needles.is_empty() || aux.trim().is_empty() {
        return text;
    }
    let found_in = |haystack: &str| {
        let key = search_key(haystack);
        needles
            .iter()
            .any(|needle| !needle.is_empty() && key.contains(needle.as_str()))
    };
    if !found_in(text) && found_in(aux) {
        aux
    } else {
        text
    }
}

async fn present(
    ctx: &ToolContext,
    entries: Vec<Entry>,
    built: &Built,
    limit: usize,
    offset: usize,
) -> Result<(Vec<Value>, Vec<SourceInfo>)> {
    let page: Vec<Entry> = entries.into_iter().skip(offset).take(limit).collect();
    let keys: Vec<(i64, i64)> = page
        .iter()
        .map(|entry| (entry.fused.key.chat_id, entry.fused.key.msg_id))
        .collect();
    let rows = fetch_messages(&ctx.env.pool, &keys).await?;
    let needles = built.needles();
    let length = ctx
        .env
        .config
        .search
        .max_chars_per_result
        .min(SNIPPET_LENGTH);
    let mut hits = Vec::new();
    let mut sources = Vec::new();
    for entry in page {
        let Some(row) = rows.get(&(entry.fused.key.chat_id, entry.fused.key.msg_id)) else {
            continue;
        };
        let clean = privacy::sanitize(pick_body(row, &needles));
        let lit = privacy::one_line(&snippet(&clean, &needles, length));
        let (link, public) = row.link();
        let date = row.timestamp();
        let hit = SearchHit {
            chat_id: row.chat_id,
            chat_title: row.chat_title(),
            msg_id: row.msg_id,
            date,
            snippet: lit.clone(),
            link: Some(link),
            kind: row.kind().to_string(),
            copies: entry.copies,
            copy_chats: entry.copy_chats,
            score: (entry.fused.score * 100_000.0).round() / 100_000.0,
        };
        let mut value = serde_json::to_value(&hit)?;
        if let Some(map) = value.as_object_mut() {
            map.insert(
                "ref".to_string(),
                json!(crate::context::marker(row.chat_id, row.msg_id)),
            );
            map.insert("link_public".to_string(), json!(public));
            map.insert(
                "date_local".to_string(),
                json!(display(date, &ctx.env.zone)),
            );
            map.insert(SENDER_FIELD.to_string(), json!(row.sender_id));
        }
        hits.push(value);
        let plain: String = lit.chars().filter(|c| !matches!(c, '«' | '»')).collect();
        sources.push(row.source(&plain));
    }
    Ok((hits, sources))
}

fn page_json(
    hits: Vec<Value>,
    total: Option<usize>,
    period: Option<&Period>,
    built: &Built,
    notes: Vec<String>,
    started: Instant,
) -> Value {
    let period_view = period.map(|period| ResolvedPeriodView {
        from: period.from,
        to: period.to,
        label: period.label.clone(),
    });
    json!({
        "hits": hits,
        "total_estimate": total,
        "period": period_view,
        "query_periods": built.periods,
        "notes": notes,
        "took_ms": u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
    })
}

/// The page for this caller: senders become the aliases of the caller's conversation, which
/// is why the cache holds ids and not aliases.
fn from_cache(ctx: &ToolContext, page: CachedPage) -> SearchResult {
    let mut value = page.value;
    if let Some(hits) = value.get_mut("hits").and_then(Value::as_array_mut) {
        for hit in hits {
            let Some(map) = hit.as_object_mut() else {
                continue;
            };
            let sender = map.remove(SENDER_FIELD).and_then(|id| id.as_i64());
            map.insert("author".to_string(), json!(ctx.alias_of(sender)));
        }
    }
    SearchResult {
        value,
        sources: page.sources,
        chats: page.chats,
    }
}

#[cfg(test)]
mod tests;

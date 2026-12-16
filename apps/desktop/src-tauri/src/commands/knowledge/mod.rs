//! Search over the Telegram archive (Q69): the index's status, queries, a message with its
//! neighbours, periods such as "last week" turned into exact bounds, and a rebuild.
//!
//! The index is kept up to date by one thread ([`KnowledgeHost`]), started the first time a
//! command asks for the archive and stopped when the application exits. Readers open their
//! own connections. Every command checks what it was given on its own thread, before any
//! background work, and none of them writes into the archive. A message's text never goes to
//! a log or into an error.

pub mod errors;
pub mod host;
pub mod packs;
pub mod places;
pub mod userdata;

#[cfg(test)]
mod tests;

use std::sync::Arc;

use homedeck_chats::UtcSeconds;
use homedeck_knowledge::index::{
    Context, MAX_CONTEXT, MAX_LIMIT, SearchHit, SearchOptions, SearchPage, SearchRequest,
    SearchSources, Sort, TOTAL_CAP,
};
use homedeck_knowledge::packs::{PackRegistry, pack_index_path};
use homedeck_knowledge::period::{self, PeriodContext};
use homedeck_knowledge::query::{MAX_QUERY_CHARS, Query};
use tauri::{AppHandle, Emitter, Runtime, State};

use super::blocking;
use crate::dto::{
    KnowledgeContext, KnowledgeContextMessage, KnowledgeFilters, KnowledgeHit,
    KnowledgeIndexStatus, KnowledgePage, KnowledgeResolvedPeriod, KnowledgeSort,
};
use crate::error::{CommandError, CommandResult, code};
use crate::state::AppState;

pub use host::{EmitIndex, KnowledgeHost, Target};
pub use places::{Active, Places};

pub const INDEX_EVENT: &str = "knowledge:index";

const MAX_FILTER_CHARS: usize = 200;
const MAX_PERIOD_CHARS: usize = 100;

pub fn emitter<R: Runtime>(app: &AppHandle<R>) -> EmitIndex {
    let app = app.clone();
    Arc::new(move |status| {
        let _ = app.emit(INDEX_EVENT, status);
    })
}

/// Points the indexer at the archive in use, unless the folder is not there: looking at a
/// missing folder creates nothing.
pub fn keep_indexed(host: &KnowledgeHost, active: &Active, emit: EmitIndex) {
    if active.archive.root.is_dir() {
        host.point_at(
            Target {
                root: active.archive.root.clone(),
                index: active.index.clone(),
            },
            emit,
        );
    }
}

fn invalid(message: impl std::fmt::Display) -> CommandError {
    CommandError::coded(code::QUERY_INVALID, message)
}

/// The query as the index reads it: the text, then the filters that have no place in it.
pub fn composed_query(text: &str, filters: &KnowledgeFilters) -> String {
    let mut query = text.trim().to_string();
    for (on, term) in [
        (filters.links, "has:link"),
        (filters.media, "has:media"),
        (filters.replies, "is:reply"),
        (filters.deleted, "is:deleted"),
    ] {
        if on {
            if !query.is_empty() {
                query.push(' ');
            }
            query.push_str(term);
        }
    }
    query
}

fn blank_to_none(
    value: &Option<String>,
    longest: usize,
    what: &str,
) -> CommandResult<Option<String>> {
    match value
        .as_deref()
        .map(str::trim)
        .filter(|text| !text.is_empty())
    {
        None => Ok(None),
        Some(text) if text.chars().count() > longest => Err(invalid(format!(
            "the {what} is longer than {longest} characters"
        ))),
        Some(text) => Ok(Some(text.to_string())),
    }
}

/// A search's arguments, checked and ready.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchArgs {
    pub text: String,
    pub chat: Option<String>,
    pub period: Option<String>,
    pub sort: Sort,
    pub limit: u32,
    pub offset: u32,
}

pub fn check_search(
    query: &str,
    filters: &KnowledgeFilters,
    sort: KnowledgeSort,
    limit: u32,
    offset: u32,
) -> CommandResult<SearchArgs> {
    if query.chars().count() > MAX_QUERY_CHARS {
        return Err(invalid(format!(
            "the query is longer than {MAX_QUERY_CHARS} characters"
        )));
    }
    if limit == 0 || limit > MAX_LIMIT {
        return Err(invalid(format!("a page holds 1 to {MAX_LIMIT} results")));
    }
    if u64::from(offset) > TOTAL_CAP {
        return Err(invalid("the page asked for is out of range"));
    }
    let chat = blank_to_none(&filters.chat, MAX_FILTER_CHARS, "chat")?;
    let period = blank_to_none(&filters.period, MAX_PERIOD_CHARS, "period")?;
    let text = composed_query(query, filters);
    // Parsing here makes a mistake in the query the answer of this call, not of a task
    // that started and then failed.
    let parsed = Query::parse(&text).map_err(invalid)?;
    if parsed.is_empty() && chat.is_none() && period.is_none() {
        return Err(invalid("the query is empty"));
    }
    Ok(SearchArgs {
        text,
        chat,
        period,
        sort: match sort {
            KnowledgeSort::Newest => Sort::Newest,
            KnowledgeSort::Oldest => Sort::Oldest,
            KnowledgeSort::Relevance => Sort::Relevance,
        },
        limit,
        offset,
    })
}

/// This moment, for every command of the archive, the index and the packs.
pub fn now() -> UtcSeconds {
    UtcSeconds(homedeck_core::time::unix_timestamp_now())
}

/// The live index, and the mounted packs whose index the indexer has built. The demo
/// archive is searched alone.
fn sources(places: &Places, active: &Active) -> SearchSources {
    let mut sources = SearchSources::new(&active.index);
    if active.archive.is_demo() {
        return sources;
    }
    let Ok(registry) = PackRegistry::open(&places.settings_dir) else {
        return sources;
    };
    for pack in registry.mounted() {
        if let Ok(index) = pack_index_path(&places.data_dir, &pack.id)
            && index.is_file()
        {
            sources = sources.with_pack(pack.id, index);
        }
    }
    sources
}

fn hit_of(hit: SearchHit, demo: bool) -> KnowledgeHit {
    KnowledgeHit {
        chat_id: hit.chat_id,
        chat_title: hit.chat_title,
        msg_id: hit.msg_id,
        date: hit.date.0,
        text: hit.text,
        edited: hit.edited,
        deleted: hit.deleted,
        reply_to: hit.reply_to,
        media_type: hit.media_type,
        link: hit.link.filter(|_| !demo),
    }
}

fn page_of(page: SearchPage, demo: bool, index: KnowledgeIndexStatus) -> KnowledgePage {
    KnowledgePage {
        hits: page.hits.into_iter().map(|hit| hit_of(hit, demo)).collect(),
        total: page.total,
        total_is_exact: page.total_is_exact,
        searched_only_newest: page.searched_only_newest,
        periods: page.periods,
        index,
    }
}

pub fn status(
    places: &Places,
    host: &KnowledgeHost,
    emit: EmitIndex,
) -> CommandResult<KnowledgeIndexStatus> {
    let active = places.active()?;
    keep_indexed(host, &active, emit);
    Ok(host.status())
}

pub fn search(
    places: &Places,
    host: &KnowledgeHost,
    emit: EmitIndex,
    args: &SearchArgs,
) -> CommandResult<KnowledgePage> {
    let active = places.active()?;
    keep_indexed(host, &active, emit);
    let zone = PeriodContext::in_system_zone(now());
    let page = sources(places, &active).search_with(
        &SearchRequest {
            text: &args.text,
            chat: args.chat.as_deref(),
            period: args.period.as_deref(),
            sort: args.sort,
            limit: args.limit,
            offset: args.offset,
        },
        &SearchOptions::default(),
        &zone,
    )?;
    Ok(page_of(page, active.archive.is_demo(), host.status()))
}

pub fn context(
    places: &Places,
    host: &KnowledgeHost,
    emit: EmitIndex,
    chat_id: i64,
    msg_id: i64,
    before: u32,
    after: u32,
) -> CommandResult<KnowledgeContext> {
    let active = places.active()?;
    keep_indexed(host, &active, emit);
    let found: Option<Context> =
        sources(places, &active).context(&chat_id.to_string(), msg_id, before, after)?;
    let found = found
        .ok_or_else(|| CommandError::coded(code::NOT_FOUND, "the index has no such message"))?;
    Ok(KnowledgeContext {
        chat_id: found.chat_id,
        chat_title: found.chat_title,
        messages: found
            .messages
            .into_iter()
            .map(|message| KnowledgeContextMessage {
                msg_id: message.msg_id,
                date: message.date.0,
                text: message.text,
                edited: message.edited,
                deleted: message.deleted,
                reply_to: message.reply_to,
                is_target: message.is_target,
            })
            .collect(),
    })
}

pub fn check_context(before: u32, after: u32) -> CommandResult<()> {
    if before > MAX_CONTEXT || after > MAX_CONTEXT {
        return Err(invalid(format!(
            "at most {MAX_CONTEXT} messages can be shown on each side"
        )));
    }
    Ok(())
}

pub fn resolve_period(
    text: &str,
    context: &PeriodContext,
) -> CommandResult<KnowledgeResolvedPeriod> {
    let resolved = period::resolve(text, context).ok_or_else(|| {
        CommandError::coded(code::PERIOD_UNRECOGNIZED, "this period is not understood")
    })?;
    Ok(KnowledgeResolvedPeriod {
        since: resolved.since.0,
        until: resolved.until.0,
        time_zone: resolved.time_zone,
        label: resolved.label,
        source: resolved.source,
    })
}

pub fn check_period_text(text: &str) -> CommandResult<()> {
    if text.trim().is_empty() || text.chars().count() > MAX_PERIOD_CHARS {
        return Err(CommandError::coded(
            code::PERIOD_UNRECOGNIZED,
            "this period is not understood",
        ));
    }
    Ok(())
}

pub fn rebuild(
    places: &Places,
    host: &KnowledgeHost,
    emit: EmitIndex,
) -> CommandResult<KnowledgeIndexStatus> {
    let active = places.active()?;
    if !active.archive.root.is_dir() {
        return Err(CommandError::coded(
            code::INDEX_UNAVAILABLE,
            "there is no archive to index",
        ));
    }
    keep_indexed(host, &active, emit);
    if !host.rebuild() {
        return Err(CommandError::coded(
            code::INDEX_UNAVAILABLE,
            "the indexer is not running",
        ));
    }
    Ok(host.status())
}

/// The state of the index of the archive in use.
#[tauri::command]
pub async fn knowledge_status<R: Runtime>(
    app: AppHandle<R>,
    state: State<'_, AppState>,
) -> CommandResult<KnowledgeIndexStatus> {
    let (host, emit) = (Arc::clone(&state.knowledge), emitter(&app));
    blocking(move || status(&Places::resolve()?, &host, emit)).await
}

/// One page of the messages that match, newest first unless told otherwise.
#[tauri::command]
pub async fn knowledge_search<R: Runtime>(
    app: AppHandle<R>,
    state: State<'_, AppState>,
    query: String,
    filters: KnowledgeFilters,
    sort: KnowledgeSort,
    limit: u32,
    offset: u32,
) -> CommandResult<KnowledgePage> {
    let args = check_search(&query, &filters, sort, limit, offset)?;
    let (host, emit) = (Arc::clone(&state.knowledge), emitter(&app));
    blocking(move || search(&Places::resolve()?, &host, emit, &args)).await
}

/// A message with the messages before and after it, from the index.
#[tauri::command]
pub async fn knowledge_context<R: Runtime>(
    app: AppHandle<R>,
    state: State<'_, AppState>,
    chat_id: i64,
    msg_id: i64,
    before: u32,
    after: u32,
) -> CommandResult<KnowledgeContext> {
    check_context(before, after)?;
    let (host, emit) = (Arc::clone(&state.knowledge), emitter(&app));
    blocking(move || {
        context(
            &Places::resolve()?,
            &host,
            emit,
            chat_id,
            msg_id,
            before,
            after,
        )
    })
    .await
}

/// A period written in words or as a date, as exact bounds in this computer's time zone.
#[tauri::command]
pub async fn knowledge_resolve_period(text: String) -> CommandResult<KnowledgeResolvedPeriod> {
    check_period_text(&text)?;
    blocking(move || resolve_period(&text, &PeriodContext::in_system_zone(now()))).await
}

/// Deletes the index and builds it again from the archive, in the background.
#[tauri::command]
pub async fn knowledge_rebuild_index<R: Runtime>(
    app: AppHandle<R>,
    state: State<'_, AppState>,
) -> CommandResult<KnowledgeIndexStatus> {
    let (host, emit) = (Arc::clone(&state.knowledge), emitter(&app));
    blocking(move || rebuild(&Places::resolve()?, &host, emit)).await
}

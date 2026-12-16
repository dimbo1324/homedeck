//! `homedeck knowledge`: search in the Telegram archive. Local only.
//!
//! A search first brings the index up to date, which costs one `stat` per part when nothing
//! changed. When another homedeck is doing that already, the index is read as it is.

mod index;
mod locate;
mod notes;
mod packs;

use homedeck_knowledge::index::{
    Context, IndexWriter, SearchOptions, SearchPage, SearchRequest, Sort,
};
use homedeck_knowledge::period::PeriodContext;
use serde::Serialize;

pub(crate) use index::open_everything;
pub(crate) use locate::locate;

use crate::cli::{
    ArchiveArgs, KnowledgeArgs, KnowledgeCommand, KnowledgeContextArgs, KnowledgeSearchArgs,
    SortArg,
};
use crate::error::{CliError, Result};
use crate::exit::Outcome;
use crate::output::{self, Format};
use index::{index as build_index, now};

pub(crate) fn run(args: &KnowledgeArgs, format: Format) -> Result<Outcome> {
    match &args.command {
        KnowledgeCommand::Search(args) => search(args, format),
        KnowledgeCommand::Context(args) => context(args, format),
        KnowledgeCommand::Reindex(args) => reindex(args, format),
        KnowledgeCommand::Packs(args) => packs::run(args, format),
        KnowledgeCommand::Notes(args) => notes::run(args, format),
    }
}

#[derive(Serialize)]
struct HitPayload<'a> {
    chat_id: i64,
    chat: &'a str,
    msg_id: i64,
    date: String,
    text: &'a str,
    edited: bool,
    deleted: bool,
    reply_to: Option<i64>,
    media: Option<&'a str>,
    link: Option<&'a str>,
}

#[derive(Serialize)]
struct SearchPayload<'a> {
    total: u64,
    total_is_exact: bool,
    searched_only_newest: Option<u64>,
    periods: &'a [String],
    skipped_packs: &'a [String],
    hits: Vec<HitPayload<'a>>,
}

impl<'a> SearchPayload<'a> {
    fn new(page: &'a SearchPage) -> Self {
        Self {
            total: page.total,
            total_is_exact: page.total_is_exact,
            searched_only_newest: page.searched_only_newest,
            periods: &page.periods,
            skipped_packs: &page.skipped_sources,
            hits: page
                .hits
                .iter()
                .map(|hit| HitPayload {
                    chat_id: hit.chat_id,
                    chat: &hit.chat_title,
                    msg_id: hit.msg_id,
                    date: hit.date.format_z(),
                    text: &hit.text,
                    edited: hit.edited,
                    deleted: hit.deleted,
                    reply_to: hit.reply_to,
                    media: hit.media_type.as_deref(),
                    link: hit.link.as_deref(),
                })
                .collect(),
        }
    }
}

fn search(args: &KnowledgeSearchArgs, format: Format) -> Result<Outcome> {
    let zone = match &args.zone {
        None => PeriodContext::in_system_zone(now()),
        Some(name) => PeriodContext::in_zone(now(), name)
            .ok_or_else(|| CliError::message(format!("there is no time zone named {name}")))?,
    };
    let request = SearchRequest {
        text: &args.query,
        chat: args.chat.as_deref(),
        period: args.period.as_deref(),
        sort: match args.sort {
            SortArg::Newest => Sort::Newest,
            SortArg::Oldest => Sort::Oldest,
            SortArg::Relevance => Sort::Relevance,
        },
        limit: args.limit,
        offset: args.offset,
    };
    let page = open_everything(&locate(&args.archive)?)?
        .sources
        .search_with(&request, &SearchOptions::default(), &zone)?;
    if format.is_json() {
        output::emit_json("knowledge_search", SearchPayload::new(&page))?;
        return Ok(Outcome::Success);
    }
    for period in &page.periods {
        output::line(format!("Period: {period}"));
    }
    for hit in &page.hits {
        output::line(format!(
            "{}  {}  #{}{}",
            hit.date,
            printable(&hit.chat_title),
            hit.msg_id,
            marks(hit.edited, hit.deleted)
        ));
        output::line(format!("    {}", printable(&hit.text)));
        if let Some(link) = &hit.link {
            output::line(format!("    {}", printable(link)));
        }
    }
    output::line(format!(
        "Shown {} of {}{}.",
        page.hits.len(),
        if page.total_is_exact {
            ""
        } else {
            "more than "
        },
        page.total
    ));
    if let Some(rows) = page.searched_only_newest {
        output::line(format!(
            "A text of one or two letters is looked for in the newest {rows} messages only."
        ));
    }
    Ok(Outcome::Success)
}

fn marks(edited: bool, deleted: bool) -> &'static str {
    match (edited, deleted) {
        (false, false) => "",
        (true, false) => "  (edited)",
        (false, true) => "  (deleted)",
        (true, true) => "  (edited, deleted)",
    }
}

/// One line without control characters: a message is written by a stranger, and an escape
/// sequence in it must not reach the terminal.
pub(super) fn printable(text: &str) -> String {
    let cleaned: String = text
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    cleaned.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[derive(Serialize)]
struct ContextMessagePayload<'a> {
    msg_id: i64,
    date: String,
    text: &'a str,
    edited: bool,
    deleted: bool,
    reply_to: Option<i64>,
    is_target: bool,
}

#[derive(Serialize)]
struct ContextPayload<'a> {
    chat_id: i64,
    chat: &'a str,
    messages: Vec<ContextMessagePayload<'a>>,
}

impl<'a> ContextPayload<'a> {
    fn new(found: &'a Context) -> Self {
        Self {
            chat_id: found.chat_id,
            chat: &found.chat_title,
            messages: found
                .messages
                .iter()
                .map(|message| ContextMessagePayload {
                    msg_id: message.msg_id,
                    date: message.date.format_z(),
                    text: &message.text,
                    edited: message.edited,
                    deleted: message.deleted,
                    reply_to: message.reply_to,
                    is_target: message.is_target,
                })
                .collect(),
        }
    }
}

fn context(args: &KnowledgeContextArgs, format: Format) -> Result<Outcome> {
    let found = open_everything(&locate(&args.archive)?)?
        .sources
        .context(&args.chat, args.msg_id, args.before, args.after)?
        .ok_or_else(|| CliError::message(format!("the chat has no message {}", args.msg_id)))?;
    if format.is_json() {
        output::emit_json("knowledge_context", ContextPayload::new(&found))?;
        return Ok(Outcome::Success);
    }
    output::line(printable(&found.chat_title));
    for message in &found.messages {
        output::line(format!(
            "{} {}  #{}{}  {}",
            if message.is_target { ">" } else { " " },
            message.date,
            message.msg_id,
            marks(message.edited, message.deleted),
            printable(&message.text)
        ));
    }
    Ok(Outcome::Success)
}

#[derive(Serialize)]
struct ReindexPayload {
    archive: String,
    messages: u64,
    postponed_chats: usize,
}

fn reindex(args: &ArchiveArgs, format: Format) -> Result<Outcome> {
    let location = locate(args)?;
    let mut writer = IndexWriter::create(&location.index, &location.root)?;
    let progress = build_index(&mut writer, &location.root)?;
    let payload = ReindexPayload {
        archive: location.root.display().to_string(),
        messages: progress.map_or(0, |progress| progress.indexed),
        postponed_chats: progress.map_or(0, |progress| progress.postponed),
    };
    if format.is_json() {
        output::emit_json("knowledge_reindex", payload)?;
        return Ok(Outcome::Success);
    }
    output::line(format!(
        "Indexed {} messages of {}.",
        payload.messages, payload.archive
    ));
    if payload.postponed_chats > 0 {
        output::line(format!(
            "{} chat(s) could not be read now; the next search tries them again.",
            payload.postponed_chats
        ));
    }
    Ok(Outcome::Success)
}

#[cfg(test)]
mod tests {
    use super::printable;

    #[test]
    fn an_escape_sequence_in_a_message_never_reaches_the_terminal() {
        assert_eq!(printable("a\u{1b}[2Jb\r\nc\u{9b}d"), "a [2Jb c d");
    }
}

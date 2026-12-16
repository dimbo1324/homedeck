//! How a message is written for a model: one line of facts, one of text.

use homedeck_ai::tools::{PrivacyPolicy, SourceRef, ToolContext, ToolOutput};
use jiff::Timestamp;
use serde_json::{Value, json};

use super::period_context;
use super::privacy;

/// A message ready to be written, with the facts the interface shows beside it.
pub(crate) struct Line<'a> {
    pub chat_id: i64,
    pub msg_id: i64,
    pub chat_title: Option<&'a str>,
    pub date: i64,
    pub sender_id: Option<i64>,
    pub reply_to: Option<i64>,
    pub text: &'a str,
    pub deleted: bool,
    pub edited: bool,
    pub marked: bool,
    pub thread: Option<i64>,
    pub also_in_chats: Option<u64>,
}

pub(crate) struct Rendered {
    pub text: String,
    pub item: Value,
    pub source: SourceRef,
}

pub(crate) fn local_time(context: &ToolContext, seconds: i64) -> String {
    let zone = period_context(context).zone;
    Timestamp::from_second(seconds)
        .map(|moment| moment.to_zoned(zone).strftime("%Y-%m-%d %H:%M").to_string())
        .unwrap_or_else(|_| "unknown time".to_string())
}

pub(crate) fn render(line: &Line<'_>, context: &mut ToolContext) -> Rendered {
    let policy: PrivacyPolicy = context.privacy;
    let source = SourceRef {
        chat_id: line.chat_id,
        msg_id: line.msg_id,
    };
    let alias = match line.sender_id {
        Some(id) => context.aliases.alias(id),
        None => "unknown".to_string(),
    };
    let snippet = privacy::snippet(line.text, &policy);
    let mut facts = vec![format!(
        "{} {}",
        source.marker(),
        local_time(context, line.date)
    )];
    if let Some(title) = line.chat_title {
        facts.push(privacy::label(title));
    }
    facts.push(alias.clone());
    if let Some(reply) = line.reply_to {
        facts.push(format!("reply to {reply}"));
    }
    if let Some(thread) = line.thread.filter(|thread| *thread != line.msg_id) {
        facts.push(format!("thread {thread}"));
    }
    if let Some(copies) = line.also_in_chats.filter(|copies| *copies > 0) {
        facts.push(format!("also in {copies} other chats"));
    }
    if line.deleted {
        facts.push("deleted".to_string());
    }
    if line.edited {
        facts.push("edited".to_string());
    }
    if line.marked {
        facts.push("this message".to_string());
    }
    let text = format!("{}\n  {snippet}\n", facts.join(" · "));
    let item = json!({
        "chat_id": line.chat_id,
        "msg_id": line.msg_id,
        "chat_title": line.chat_title.map(privacy::label),
        "date": line.date,
        "alias": alias,
        "reply_to": line.reply_to,
        "thread": line.thread,
        "also_in_chats": line.also_in_chats,
        "snippet": snippet,
        "deleted": line.deleted,
    });
    Rendered { text, item, source }
}

/// A call that worked: what the model reads, what the interface shows, and the messages it may
/// cite from now on.
pub(crate) fn answer(text: String, structured: Value, citations: Vec<SourceRef>) -> ToolOutput {
    ToolOutput {
        text,
        structured: Some(structured),
        is_error: false,
        citations,
    }
}

pub(crate) fn tokens(text: &str) -> u64 {
    homedeck_tokens::estimate_tokens_fallback(text.len() as u64)
}

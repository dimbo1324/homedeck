//! The two tools about notes. `search_notes` reads the user's saved notes; `save_note_draft`
//! writes nothing at all: it checks a proposal and hands it back for the person to confirm.

use homedeck_ai::tools::{PrivacyPolicy, SourceRef, ToolContext, ToolOutput};
use homedeck_chats::UtcSeconds;
use serde_json::{Value, json};

use super::KnowledgeToolBox;
use super::context_tool::parse_ref;
use super::format::{local_time, tokens};
use super::{period_context, privacy};
use crate::period;
use crate::userdata::{
    MAX_BODY_CHARS, MAX_NOTE_LIMIT, MAX_SOURCES, Note, NoteOrigin, NoteSearch, NoteSource,
    NoteWrite, UserData,
};

const DEFAULT_NOTE_LIMIT: u64 = 10;
const MAX_QUERY_CHARS: usize = 500;

fn strings(arguments: &Value, key: &str) -> Vec<String> {
    arguments[key]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(str::to_string)
        .collect()
}

/// A note's text for a model: secrets out, phones and addresses masked as for any message,
/// and a look-alike of a citation marker made harmless. Long notes are kept whole up to the
/// size a note may have.
fn note_policy(context: &ToolContext) -> PrivacyPolicy {
    PrivacyPolicy {
        max_snippet_chars: MAX_BODY_CHARS,
        ..context.privacy
    }
}

fn marker(note: &Note) -> Vec<SourceRef> {
    note.sources
        .iter()
        .map(|source| SourceRef {
            chat_id: source.chat_id,
            msg_id: source.msg_id,
        })
        .collect()
}

impl KnowledgeToolBox {
    pub(super) fn search_notes(&self, arguments: &Value, context: &mut ToolContext) -> ToolOutput {
        let query = arguments["query"].as_str().unwrap_or("").trim().to_string();
        if query.chars().count() > MAX_QUERY_CHARS {
            return ToolOutput::error("query is at most 500 characters");
        }
        let tags = strings(arguments, "tags");
        let limit = arguments["limit"]
            .as_u64()
            .unwrap_or(DEFAULT_NOTE_LIMIT)
            .clamp(1, u64::from(MAX_NOTE_LIMIT)) as u32;
        let include_outdated = arguments["include_outdated"].as_bool().unwrap_or(true);
        let found = match self.notes.as_deref().filter(|path| path.is_file()) {
            None => Vec::new(),
            Some(path) => {
                let data = match UserData::open(path, context.now_unix) {
                    Ok(data) => data,
                    Err(_) => return ToolOutput::error("the notes cannot be read right now"),
                };
                let search = NoteSearch {
                    query: &query,
                    tags: &tags,
                    include_outdated,
                    limit,
                };
                match data.search_notes(&search, context.now_unix) {
                    Ok(found) => found,
                    Err(_) => return ToolOutput::error("the notes cannot be read right now"),
                }
            }
        };
        let policy = note_policy(context);
        let mut text = format!("notes: {}\n", found.len());
        let mut items = Vec::new();
        let mut citations = Vec::new();
        let mut spent = tokens(&text) + 24;
        for hit in &found {
            let note = &hit.note;
            let mut facts = vec![format!("note {}", note.id), privacy::label(&note.title)];
            if hit.outdated {
                let until = note
                    .valid_to
                    .map_or_else(String::new, |to| local_time(context, to));
                facts.push(format!("OUTDATED, valid until {until}"));
            }
            if !note.tags.is_empty() {
                let tags: Vec<String> = note.tags.iter().map(|tag| privacy::label(tag)).collect();
                facts.push(format!("tags: {}", tags.join(", ")));
            }
            let body = privacy::snippet(&note.body, &policy);
            let sources: Vec<SourceRef> = marker(note);
            let mut entry = format!("{}\n  {body}\n", facts.join(" · "));
            if !sources.is_empty() {
                let markers: Vec<String> = sources.iter().map(SourceRef::marker).collect();
                entry.push_str(&format!("  based on: {}\n", markers.join(" ")));
            }
            let cost = tokens(&entry);
            if !items.is_empty() && spent + cost > context.output_tokens {
                break;
            }
            spent += cost;
            text.push_str(&entry);
            items.push(json!({
                "id": note.id,
                "title": privacy::label(&note.title),
                "snippet": body,
                "tags": note.tags,
                "outdated": hit.outdated,
                "valid_from": note.valid_from,
                "valid_to": note.valid_to,
                "sources": sources.iter().map(SourceRef::marker).collect::<Vec<_>>(),
            }));
            citations.extend(sources);
        }
        if items.is_empty() {
            text.push_str("no notes matched\n");
        }
        ToolOutput {
            text,
            structured: Some(json!({ "notes": items })),
            is_error: false,
            citations,
        }
    }

    /// Checks a proposed note and returns it as a draft. Nothing is stored here, and this
    /// tool has no way to store anything: the notes database is never opened.
    pub(super) fn save_note_draft(
        &self,
        arguments: &Value,
        context: &mut ToolContext,
    ) -> ToolOutput {
        let mut sources = Vec::new();
        for reference in strings(arguments, "sources").iter().take(MAX_SOURCES + 1) {
            let Some((chat_id, msg_id)) = parse_ref(reference) else {
                return ToolOutput::error("sources look like c:<chat_id>:<msg_id>");
            };
            sources.push(NoteSource { chat_id, msg_id });
        }
        let (valid_from, valid_to) = match (
            bound(arguments, "valid_from", context, false),
            bound(arguments, "valid_to", context, true),
        ) {
            (Ok(from), Ok(to)) => (from, to),
            (Err(output), _) | (_, Err(output)) => return output,
        };
        let write = NoteWrite {
            title: homedeck_security::redact_secrets(arguments["title"].as_str().unwrap_or("")),
            body: homedeck_security::redact_secrets(arguments["body"].as_str().unwrap_or("")),
            tags: strings(arguments, "tags"),
            valid_from,
            valid_to,
            origin: NoteOrigin::Assistant,
            sources,
            ..NoteWrite::new("", "")
        };
        if let Err(error) = write.check() {
            return ToolOutput::error(error.to_string());
        }
        let found = match self.sources() {
            Ok(sources) => sources,
            Err(output) => return output,
        };
        let mut citations = Vec::new();
        for source in &write.sources {
            match found.context(&source.chat_id.to_string(), source.msg_id, 0, 0) {
                Ok(Some(_)) => citations.push(SourceRef {
                    chat_id: source.chat_id,
                    msg_id: source.msg_id,
                }),
                _ => {
                    return ToolOutput::error(format!(
                        "{} is not a message of the archive; cite only what the tools returned",
                        SourceRef {
                            chat_id: source.chat_id,
                            msg_id: source.msg_id
                        }
                        .marker()
                    ));
                }
            }
        }
        let title = privacy::label(&write.title);
        ToolOutput {
            text: format!(
                "draft note \"{title}\" is ready and NOT saved. The user reviews and saves it in \
                 the app; tell them so.\n"
            ),
            structured: Some(json!({
                "saved": false,
                "draft": {
                    "title": write.title,
                    "body": write.body,
                    "tags": write.tags,
                    "valid_from": write.valid_from,
                    "valid_to": write.valid_to,
                    "sources": citations.iter().map(SourceRef::marker).collect::<Vec<_>>(),
                },
            })),
            is_error: false,
            citations,
        }
    }
}

/// An ISO date or time of the arguments as seconds: the start of the day for `valid_from`, the
/// last second of it for `valid_to`, in the user's own zone.
fn bound(
    arguments: &Value,
    key: &str,
    context: &ToolContext,
    end: bool,
) -> Result<Option<i64>, ToolOutput> {
    let Some(text) = arguments[key]
        .as_str()
        .map(str::trim)
        .filter(|t| !t.is_empty())
    else {
        return Ok(None);
    };
    if let Some(moment) = UtcSeconds::parse(text) {
        return Ok(Some(moment.0));
    }
    match period::resolve(text, &period_context(context)) {
        Some(resolved) if text.bytes().all(|b| b.is_ascii_digit() || b == b'-') => {
            Ok(Some(if end {
                resolved.until.0 - 1
            } else {
                resolved.since.0
            }))
        }
        _ => Err(ToolOutput::error(format!(
            "{key} is an ISO date such as 2026-10-01"
        ))),
    }
}

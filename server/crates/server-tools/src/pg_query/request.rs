//! The part of a search that does not come from the query text: the chats the caller may
//! read, the period and the kinds of message wanted.

use knowledge_core::period::Period;

use super::{Bind, Fragment};
use crate::context::Access;
use crate::error::{Result, ToolError};

pub(crate) struct RequestFilter<'a> {
    pub access: &'a Access,
    pub period: Option<&'a Period>,
    pub types: &'a [String],
}

const KNOWN_TYPES: &str = "text, voice, photo, link, document, audio, video, sticker";

pub(super) fn media_is(types: &[&str]) -> Fragment {
    let types: Vec<String> = types.iter().map(|kind| (*kind).to_string()).collect();
    Fragment::sql(
        "(EXISTS (SELECT 1 FROM message_media mm WHERE mm.chat_id = m.chat_id \
         AND mm.msg_id = m.msg_id AND mm.type = ANY(",
    )
    .bind(Bind::Texts(types.clone()))
    .text(")) OR m.media ->> 'type' = ANY(")
    .bind(Bind::Texts(types))
    .text("))")
}

pub(super) fn has_link() -> Fragment {
    Fragment::sql("COALESCE(cardinality(m.urls), 0) > 0")
}

pub(super) fn has_media() -> Fragment {
    Fragment::sql(
        "(m.media IS NOT NULL OR EXISTS (SELECT 1 FROM message_media mm \
         WHERE mm.chat_id = m.chat_id AND mm.msg_id = m.msg_id))",
    )
}

fn kind_fragment(kind: &str) -> Result<Fragment> {
    Ok(match kind.trim().to_ascii_lowercase().as_str() {
        "text" => Fragment::all(vec![has_media().not(), has_link().not()]),
        "link" => has_link(),
        "voice" => media_is(&["voice", "video_note", "audio"]),
        "audio" => media_is(&["audio"]),
        "photo" => media_is(&["photo"]),
        "document" => media_is(&["document"]),
        "video" => media_is(&["video", "video_note"]),
        "sticker" => media_is(&["sticker"]),
        other => {
            return Err(ToolError::invalid(format!(
                "unknown message type `{}`; the types are {KNOWN_TYPES}",
                crate::privacy::label(other)
            )));
        }
    })
}

/// The conditions of a call, and the defaults of every search: deleted and service messages
/// stay out unless the query itself asks for them (that is the query's own part).
pub(crate) fn request_fragment(filter: &RequestFilter<'_>) -> Result<Fragment> {
    let mut parts = Vec::new();
    if let Some(ids) = filter.access.ids() {
        parts.push(
            Fragment::sql("m.chat_id = ANY(")
                .bind(Bind::Ints(ids.to_vec()))
                .text(")"),
        );
    }
    if let Some(period) = filter.period {
        parts.push(
            Fragment::sql("m.date >= ")
                .bind(Bind::Time(period.from))
                .text(" AND m.date < ")
                .bind(Bind::Time(period.to)),
        );
    }
    if !filter.types.is_empty() {
        let kinds = filter
            .types
            .iter()
            .map(|kind| kind_fragment(kind))
            .collect::<Result<Vec<_>>>()?;
        parts.push(Fragment::any(kinds));
    }
    Ok(Fragment::all(parts))
}

#[cfg(test)]
mod tests;

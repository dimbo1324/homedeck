//! The names behind a conversation's pseudonyms (`u3 (Ana)`), for the screen of this computer
//! only. A provider never received them: the tools send `u1`, `u2`, … and the table that
//! maps them back lives in `conversations.sqlite`. A name is shown only when the archive
//! itself kept senders' names.

use homedeck_chats::reader::find_message;
use homedeck_knowledge::KnowledgeError;
use homedeck_knowledge::index::IndexReader;

use super::data::open_store;
use crate::commands::knowledge::Places;
use crate::dto::AssistantPseudonym;
use crate::error::CommandResult;

fn alias_of(number: u32) -> String {
    format!("u{number}")
}

/// Each pseudonym of the conversation whose sender's name the archive holds.
pub(super) fn pseudonyms(
    places: &Places,
    conversation_id: &str,
) -> CommandResult<Vec<AssistantPseudonym>> {
    let aliases = open_store(places)?.aliases(conversation_id)?;
    let active = places.active()?;
    let reader = match IndexReader::open(&active.index) {
        Ok(reader) => reader,
        Err(KnowledgeError::NoIndex) => return Ok(Vec::new()),
        Err(error) => return Err(error.into()),
    };
    let mut named = Vec::new();
    for (sender_id, number) in aliases.pairs() {
        let Some((chat_id, msg_id, date)) = reader.newest_of_sender(sender_id)? else {
            continue;
        };
        let name = find_message(&active.archive.root, chat_id, msg_id, date)?
            .and_then(|message| message.sender_name)
            .map(|name| name.trim().to_string())
            .filter(|name| !name.is_empty());
        if let Some(name) = name {
            named.push(AssistantPseudonym {
                alias: alias_of(number),
                name,
            });
        }
    }
    Ok(named)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_alias_is_written_as_the_tools_write_it() {
        let mut aliases = homedeck_ai::tools::Aliases::default();
        assert_eq!(aliases.alias(77), alias_of(1));
        assert_eq!(aliases.alias(88), alias_of(2));
    }
}

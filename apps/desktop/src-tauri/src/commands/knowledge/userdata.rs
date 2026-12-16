//! The user's own knowledge (stage T4): notes, saved queries and the topics of the index.
//!
//! `knowledge.sqlite` is the user's data, not something derived: it is opened per command,
//! migrated forward only and never deleted here. A note is written only by a command the
//! person triggered; the assistant can propose one, never save it.

use homedeck_core::time::unix_timestamp_now;
use homedeck_knowledge::index::IndexReader;
use homedeck_knowledge::userdata::{
    Note, NoteOrigin, NoteSearch, NoteSource, NoteWrite, UserData, UserDataError, user_data_path,
};

use super::Places;
use super::blocking;
use crate::dto::{
    KnowledgeNote, KnowledgeNoteInput, KnowledgeSavedQuery, KnowledgeSource, KnowledgeTopic,
};
use crate::error::{CommandError, CommandResult, code};

/// Notes listed when no query is given.
const LISTED_NOTES: u32 = 200;
/// Notes a search returns at most.
const FOUND_NOTES: u32 = 50;

impl From<UserDataError> for CommandError {
    fn from(error: UserDataError) -> Self {
        let coded = match &error {
            UserDataError::Invalid(_) => Some(code::KNOWLEDGE_INVALID),
            UserDataError::NotFound => Some(code::NOT_FOUND),
            _ => None,
        };
        Self::new(error).with_code(coded)
    }
}

fn open() -> CommandResult<UserData> {
    let places = Places::resolve()?;
    Ok(UserData::open(
        &user_data_path(&places.data_dir),
        unix_timestamp_now(),
    )?)
}

fn view(note: Note, now: i64) -> KnowledgeNote {
    KnowledgeNote {
        outdated: note.valid_to.is_some_and(|until| until < now),
        id: note.id,
        pack_id: note.pack_id,
        title: note.title,
        body: note.body,
        tags: note.tags,
        valid_from: note.valid_from,
        valid_to: note.valid_to,
        origin: match note.origin {
            NoteOrigin::Assistant => "assistant",
            NoteOrigin::Manual => "manual",
        }
        .to_string(),
        conversation_id: note.conversation_id,
        created_at: note.created_at,
        updated_at: note.updated_at,
        sources: note
            .sources
            .iter()
            .map(|source| KnowledgeSource {
                chat_id: source.chat_id,
                msg_id: source.msg_id,
            })
            .collect(),
    }
}

/// The notes, newest first, or those a query finds.
#[tauri::command]
pub async fn knowledge_notes(query: Option<String>) -> CommandResult<Vec<KnowledgeNote>> {
    blocking(move || -> CommandResult<Vec<KnowledgeNote>> {
        let data = open()?;
        let now = unix_timestamp_now();
        let query = query.as_deref().map(str::trim).unwrap_or_default();
        if query.is_empty() {
            return Ok(data
                .notes(None, LISTED_NOTES, 0)?
                .into_iter()
                .map(|note| view(note, now))
                .collect());
        }
        let mut search = NoteSearch::new(query);
        search.limit = FOUND_NOTES;
        Ok(data
            .search_notes(&search, now)?
            .into_iter()
            .map(|hit| view(hit.note, now))
            .collect())
    })
    .await
}

/// Creates a note, or replaces the one with `id`.
#[tauri::command]
pub async fn knowledge_save_note(note: KnowledgeNoteInput) -> CommandResult<KnowledgeNote> {
    blocking(move || -> CommandResult<KnowledgeNote> {
        let mut write = NoteWrite::new(note.title.trim(), note.body.trim());
        write.tags = note
            .tags
            .iter()
            .map(|tag| tag.trim().to_string())
            .filter(|tag| !tag.is_empty())
            .collect();
        write.valid_from = note.valid_from;
        write.valid_to = note.valid_to;
        write.conversation_id = note.conversation_id;
        write.origin = if note.from_assistant {
            NoteOrigin::Assistant
        } else {
            NoteOrigin::Manual
        };
        write.sources = note
            .sources
            .iter()
            .map(|source| NoteSource {
                chat_id: source.chat_id,
                msg_id: source.msg_id,
            })
            .collect();
        write.check()?;
        let mut data = open()?;
        let now = unix_timestamp_now();
        let saved = match note.id.as_deref().filter(|id| !id.is_empty()) {
            Some(id) => data.update_note(id, &write, now)?,
            None => data.create_note(&write, now)?,
        };
        Ok(view(saved, now))
    })
    .await
}

#[tauri::command]
pub async fn knowledge_delete_note(id: String) -> CommandResult<bool> {
    blocking(move || -> CommandResult<bool> { Ok(open()?.delete_note(&id)?) }).await
}

#[tauri::command]
pub async fn knowledge_saved_queries() -> CommandResult<Vec<KnowledgeSavedQuery>> {
    blocking(|| -> CommandResult<Vec<KnowledgeSavedQuery>> {
        Ok(open()?
            .saved_queries()?
            .into_iter()
            .map(|saved| KnowledgeSavedQuery {
                id: saved.id,
                title: saved.title,
                query: saved.query,
                filters: saved.filters,
                created_at: saved.created_at,
            })
            .collect())
    })
    .await
}

/// Saves a search under a title, with the filters the Search slide had.
#[tauri::command]
pub async fn knowledge_save_query(
    title: String,
    query: String,
    filters: serde_json::Value,
) -> CommandResult<KnowledgeSavedQuery> {
    blocking(move || -> CommandResult<KnowledgeSavedQuery> {
        let saved = open()?.save_query(&title, &query, &filters, unix_timestamp_now())?;
        Ok(KnowledgeSavedQuery {
            id: saved.id,
            title: saved.title,
            query: saved.query,
            filters: saved.filters,
            created_at: saved.created_at,
        })
    })
    .await
}

#[tauri::command]
pub async fn knowledge_delete_query(id: String) -> CommandResult<bool> {
    blocking(move || -> CommandResult<bool> { Ok(open()?.delete_saved_query(&id)?) }).await
}

/// The topics of `topics.toml` with the messages of each, from the index of the archive in use.
#[tauri::command]
pub async fn knowledge_topics() -> CommandResult<Vec<KnowledgeTopic>> {
    blocking(|| -> CommandResult<Vec<KnowledgeTopic>> {
        let active = Places::resolve()?.active()?;
        let reader = match IndexReader::open(&active.index) {
            Ok(reader) => reader,
            Err(homedeck_knowledge::KnowledgeError::NoIndex) => return Ok(Vec::new()),
            Err(error) => return Err(error.into()),
        };
        Ok(reader
            .topics()?
            .into_iter()
            .map(|topic| KnowledgeTopic {
                id: topic.id,
                title: topic.title,
                messages: topic.messages,
            })
            .collect())
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_note_past_its_end_is_outdated_and_one_without_an_end_never_is() {
        let note = |valid_to| Note {
            id: "n".to_string(),
            pack_id: "live".to_string(),
            title: "t".to_string(),
            body: "b".to_string(),
            tags: Vec::new(),
            topic: None,
            valid_from: None,
            valid_to,
            origin: NoteOrigin::Manual,
            conversation_id: None,
            created_at: 1,
            updated_at: 1,
            sources: vec![NoteSource {
                chat_id: -1,
                msg_id: 2,
            }],
        };
        assert!(view(note(Some(10)), 11).outdated);
        assert!(!view(note(Some(10)), 10).outdated);
        assert!(!view(note(None), i64::MAX).outdated);
        assert_eq!(view(note(None), 0).sources[0].msg_id, 2);
    }

    #[test]
    fn an_invalid_note_carries_its_own_code() {
        let error = CommandError::from(UserDataError::Invalid("too long".to_string()));
        assert_eq!(error.code, Some(code::KNOWLEDGE_INVALID));
    }
}

use std::collections::BTreeSet;

use homedeck_chats::textnorm::search_key;
use rusqlite::{OptionalExtension, Row, params};

use super::{Result, UserData, UserDataError};
use crate::ids::new_id;

pub const MAX_TITLE_CHARS: usize = 200;
pub const MAX_BODY_CHARS: usize = 8000;
pub const MAX_SOURCES: usize = 50;
pub const MAX_TAGS: usize = 10;
const MAX_TAG_CHARS: usize = 40;
pub const MAX_NOTE_LIMIT: u32 = 20;
pub const LIVE_PACK: &str = "live";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoteOrigin {
    Manual,
    Assistant,
}

impl NoteOrigin {
    fn as_str(self) -> &'static str {
        match self {
            Self::Manual => "manual",
            Self::Assistant => "assistant",
        }
    }

    fn parse(text: &str) -> Self {
        if text == "assistant" {
            Self::Assistant
        } else {
            Self::Manual
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct NoteSource {
    pub chat_id: i64,
    pub msg_id: i64,
}

/// What a note is made of; the identifier and the times are given by the database layer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NoteWrite {
    pub pack_id: String,
    pub title: String,
    pub body: String,
    pub tags: Vec<String>,
    pub topic: Option<String>,
    pub valid_from: Option<i64>,
    pub valid_to: Option<i64>,
    pub origin: NoteOrigin,
    pub conversation_id: Option<String>,
    pub sources: Vec<NoteSource>,
}

impl NoteWrite {
    pub fn new(title: &str, body: &str) -> Self {
        Self {
            pack_id: LIVE_PACK.to_string(),
            title: title.to_string(),
            body: body.to_string(),
            tags: Vec::new(),
            topic: None,
            valid_from: None,
            valid_to: None,
            origin: NoteOrigin::Manual,
            conversation_id: None,
            sources: Vec::new(),
        }
    }

    /// The size limits of a note, which are also those of a draft the assistant proposes.
    pub fn check(&self) -> Result<()> {
        let invalid = |text: &str| Err(UserDataError::Invalid(text.to_string()));
        if self.title.trim().is_empty() || self.title.chars().count() > MAX_TITLE_CHARS {
            return invalid("a title is 1 to 200 characters");
        }
        if self.body.trim().is_empty() || self.body.chars().count() > MAX_BODY_CHARS {
            return invalid("a note's text is 1 to 8000 characters");
        }
        if self.tags.len() > MAX_TAGS
            || self
                .tags
                .iter()
                .any(|tag| tag.trim().is_empty() || tag.chars().count() > MAX_TAG_CHARS)
        {
            return invalid("a note has at most 10 tags of 1 to 40 characters");
        }
        if self.sources.len() > MAX_SOURCES {
            return invalid("a note cites at most 50 messages");
        }
        if let (Some(from), Some(to)) = (self.valid_from, self.valid_to)
            && from > to
        {
            return invalid("a note cannot end before it begins");
        }
        if self.pack_id.trim().is_empty() {
            return invalid("a note belongs to a pack, or to 'live'");
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Note {
    pub id: String,
    pub pack_id: String,
    pub title: String,
    pub body: String,
    pub tags: Vec<String>,
    pub topic: Option<String>,
    pub valid_from: Option<i64>,
    pub valid_to: Option<i64>,
    pub origin: NoteOrigin,
    pub conversation_id: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
    pub sources: Vec<NoteSource>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NoteHit {
    pub note: Note,
    /// Its validity ended before the moment the search was made for.
    pub outdated: bool,
}

#[derive(Debug, Clone)]
pub struct NoteSearch<'a> {
    pub query: &'a str,
    /// A note must carry all of these.
    pub tags: &'a [String],
    pub include_outdated: bool,
    pub limit: u32,
}

impl<'a> NoteSearch<'a> {
    pub fn new(query: &'a str) -> Self {
        Self {
            query,
            tags: &[],
            include_outdated: true,
            limit: 10,
        }
    }
}

const COLUMNS: &str = "id, pack_id, title, body, tags, topic, valid_from, valid_to, origin, \
     conversation_id, created_at, updated_at";

fn read_note(row: &Row<'_>) -> rusqlite::Result<Note> {
    let tags: String = row.get(4)?;
    Ok(Note {
        id: row.get(0)?,
        pack_id: row.get(1)?,
        title: row.get(2)?,
        body: row.get(3)?,
        tags: serde_json::from_str(&tags).unwrap_or_default(),
        topic: row.get(5)?,
        valid_from: row.get(6)?,
        valid_to: row.get(7)?,
        origin: NoteOrigin::parse(&row.get::<_, String>(8)?),
        conversation_id: row.get(9)?,
        created_at: row.get(10)?,
        updated_at: row.get(11)?,
        sources: Vec::new(),
    })
}

fn tags_json(tags: &[String]) -> String {
    let clean: Vec<&str> = tags.iter().map(|tag| tag.trim()).collect();
    serde_json::to_string(&clean).unwrap_or_else(|_| "[]".to_string())
}

impl UserData {
    pub fn create_note(&mut self, write: &NoteWrite, now: i64) -> Result<Note> {
        write.check()?;
        let id = new_id();
        let tx = self.conn.transaction()?;
        tx.execute(
            &format!("INSERT INTO notes ({COLUMNS}) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?11)"),
            params![
                id,
                write.pack_id,
                write.title.trim(),
                write.body,
                tags_json(&write.tags),
                write.topic,
                write.valid_from,
                write.valid_to,
                write.origin.as_str(),
                write.conversation_id,
                now
            ],
        )?;
        put_sources(&tx, &id, &write.sources)?;
        tx.commit()?;
        self.note(&id)?.ok_or(UserDataError::NotFound)
    }

    /// Replaces what a note says, keeping its identifier, origin and creation time.
    pub fn update_note(&mut self, id: &str, write: &NoteWrite, now: i64) -> Result<Note> {
        write.check()?;
        let tx = self.conn.transaction()?;
        let changed = tx.execute(
            "UPDATE notes SET pack_id = ?2, title = ?3, body = ?4, tags = ?5, topic = ?6, \
             valid_from = ?7, valid_to = ?8, updated_at = ?9 WHERE id = ?1",
            params![
                id,
                write.pack_id,
                write.title.trim(),
                write.body,
                tags_json(&write.tags),
                write.topic,
                write.valid_from,
                write.valid_to,
                now
            ],
        )?;
        if changed == 0 {
            return Err(UserDataError::NotFound);
        }
        tx.execute("DELETE FROM note_sources WHERE note_id = ?1", [id])?;
        put_sources(&tx, id, &write.sources)?;
        tx.commit()?;
        self.note(id)?.ok_or(UserDataError::NotFound)
    }

    /// Deletes the note and, with it, the messages it cited. `false` when there was none.
    pub fn delete_note(&mut self, id: &str) -> Result<bool> {
        Ok(self.conn.execute("DELETE FROM notes WHERE id = ?1", [id])? > 0)
    }

    pub fn note(&self, id: &str) -> Result<Option<Note>> {
        let note = self
            .conn
            .query_row(
                &format!("SELECT {COLUMNS} FROM notes WHERE id = ?1"),
                [id],
                read_note,
            )
            .optional()?;
        note.map(|note| self.with_sources(note)).transpose()
    }

    /// The newest notes first, optionally of one pack.
    pub fn notes(&self, pack_id: Option<&str>, limit: u32, offset: u32) -> Result<Vec<Note>> {
        let mut statement = self.conn.prepare(&format!(
            "SELECT {COLUMNS} FROM notes WHERE (?1 IS NULL OR pack_id = ?1) \
             ORDER BY updated_at DESC, id LIMIT ?2 OFFSET ?3"
        ))?;
        let notes: Vec<Note> = statement
            .query_map(params![pack_id, limit, offset], read_note)?
            .collect::<rusqlite::Result<_>>()?;
        notes
            .into_iter()
            .map(|note| self.with_sources(note))
            .collect()
    }

    fn with_sources(&self, mut note: Note) -> Result<Note> {
        let mut statement = self.conn.prepare_cached(
            "SELECT chat_id, msg_id FROM note_sources WHERE note_id = ?1 ORDER BY chat_id, msg_id",
        )?;
        note.sources = statement
            .query_map([&note.id], |row| {
                Ok(NoteSource {
                    chat_id: row.get(0)?,
                    msg_id: row.get(1)?,
                })
            })?
            .collect::<rusqlite::Result<_>>()?;
        Ok(note)
    }

    /// Notes whose title or text hold every word of the query, as the archive's own search
    /// folds text (case, accents, "yo"), the newest first. `now` decides which are outdated.
    ///
    /// The trigram table is not asked: it does not fold accents or "yo", and the notes of one
    /// person are few enough to read through.
    pub fn search_notes(&self, search: &NoteSearch<'_>, now: i64) -> Result<Vec<NoteHit>> {
        let words: Vec<String> = search
            .query
            .split_whitespace()
            .map(search_key)
            .filter(|word| !word.is_empty())
            .collect();
        let wanted: BTreeSet<String> = search.tags.iter().map(|tag| search_key(tag)).collect();
        let mut hits = Vec::new();
        let mut statement = self.conn.prepare(&format!(
            "SELECT {COLUMNS} FROM notes ORDER BY updated_at DESC, id"
        ))?;
        let rows = statement.query_map([], read_note)?;
        for note in rows {
            let note = note?;
            let haystack = search_key(&format!("{} {}", note.title, note.body));
            let tags: BTreeSet<String> = note.tags.iter().map(|tag| search_key(tag)).collect();
            let outdated = note.valid_to.is_some_and(|to| to < now);
            if (outdated && !search.include_outdated)
                || !words.iter().all(|word| haystack.contains(word.as_str()))
                || !wanted.is_subset(&tags)
            {
                continue;
            }
            hits.push(NoteHit {
                note: self.with_sources(note)?,
                outdated,
            });
            if hits.len() >= search.limit.clamp(1, MAX_NOTE_LIMIT) as usize {
                break;
            }
        }
        Ok(hits)
    }
}

fn put_sources(
    tx: &rusqlite::Transaction<'_>,
    id: &str,
    sources: &[NoteSource],
) -> rusqlite::Result<()> {
    let mut insert = tx.prepare_cached(
        "INSERT OR IGNORE INTO note_sources (note_id, chat_id, msg_id) VALUES (?1, ?2, ?3)",
    )?;
    for source in sources {
        insert.execute(params![id, source.chat_id, source.msg_id])?;
    }
    Ok(())
}

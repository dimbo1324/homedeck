use std::collections::HashSet;
use std::hash::{BuildHasher, Hasher};
use std::sync::atomic::{AtomicU64, Ordering};

use homedeck_ai::chat::Block;
use homedeck_ai::tools::{Aliases, SourceRef};
use rusqlite::{OptionalExtension, params};
use serde::Serialize;

use super::ConversationStore;
use crate::error::{AssistantError, Result};

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ConversationInfo {
    pub id: String,
    pub title: String,
    pub profile_id: String,
    pub model: String,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TurnRole {
    User,
    Assistant,
    Tool,
}

impl TurnRole {
    fn word(self) -> &'static str {
        match self {
            Self::User => "user",
            Self::Assistant => "assistant",
            Self::Tool => "tool",
        }
    }

    fn from_word(word: &str) -> Self {
        match word {
            "assistant" => Self::Assistant,
            "tool" => Self::Tool,
            _ => Self::User,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TurnStatus {
    Ok,
    Cancelled,
    Error,
}

impl TurnStatus {
    fn word(self) -> &'static str {
        match self {
            Self::Ok => "ok",
            Self::Cancelled => "cancelled",
            Self::Error => "error",
        }
    }

    fn from_word(word: &str) -> Self {
        match word {
            "cancelled" => Self::Cancelled,
            "error" => Self::Error,
            _ => Self::Ok,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct StoredTurn {
    pub id: i64,
    pub seq: i64,
    pub role: TurnRole,
    pub blocks: Vec<Block>,
    pub status: TurnStatus,
    pub input_tokens: Option<u64>,
    pub output_tokens: Option<u64>,
    pub created_at: i64,
}

/// An id is made here and used as a folder name for the sent log, so what comes back from the
/// outside is checked before it touches a path.
pub fn valid_conversation_id(id: &str) -> bool {
    (8..=64).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_hexdigit())
}

fn new_id(now: i64) -> String {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let mut hasher = std::collections::hash_map::RandomState::new().build_hasher();
    hasher.write_i64(now);
    hasher.write_u64(COUNTER.fetch_add(1, Ordering::Relaxed));
    hasher.write_u32(std::process::id());
    let low = hasher.finish();
    hasher.write_u64(low);
    format!("{:016x}{:016x}", hasher.finish(), low)
}

impl ConversationStore {
    pub fn create(&self, title: &str, profile_id: &str, model: &str, now: i64) -> Result<String> {
        let id = new_id(now);
        self.conn.execute(
            "INSERT INTO conversations (id, title, profile_id, model, created_at, updated_at) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?5)",
            params![id, title, profile_id, model, now],
        )?;
        Ok(id)
    }

    pub fn get(&self, id: &str) -> Result<ConversationInfo> {
        self.conn
            .query_row(
                "SELECT id, title, profile_id, model, created_at, updated_at \
                 FROM conversations WHERE id = ?1",
                [id],
                read_info,
            )
            .optional()?
            .ok_or_else(|| AssistantError::NoConversation(id.to_string()))
    }

    /// Newest first; `search` looks in titles and in the text of the turns.
    pub fn list(&self, search: Option<&str>, limit: u32) -> Result<Vec<ConversationInfo>> {
        let pattern = search
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .map(|text| format!("%{}%", text.replace('%', "\\%").replace('_', "\\_")));
        let mut statement = self.conn.prepare(
            "SELECT id, title, profile_id, model, created_at, updated_at FROM conversations c \
             WHERE archived = 0 AND (?1 IS NULL OR title LIKE ?1 ESCAPE '\\' OR EXISTS \
             (SELECT 1 FROM turns t WHERE t.conversation_id = c.id AND t.role != 'tool' \
              AND t.blocks LIKE ?1 ESCAPE '\\')) \
             ORDER BY updated_at DESC, created_at DESC LIMIT ?2",
        )?;
        let rows = statement.query_map(params![pattern, limit], read_info)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn rename(&self, id: &str, title: &str) -> Result<()> {
        let changed = self.conn.execute(
            "UPDATE conversations SET title = ?2 WHERE id = ?1",
            params![id, title],
        )?;
        if changed == 0 {
            return Err(AssistantError::NoConversation(id.to_string()));
        }
        Ok(())
    }

    /// Takes the turns, the aliases and the citations with it.
    pub fn delete(&self, id: &str) -> Result<()> {
        let changed = self
            .conn
            .execute("DELETE FROM conversations WHERE id = ?1", [id])?;
        if changed == 0 {
            return Err(AssistantError::NoConversation(id.to_string()));
        }
        Ok(())
    }

    pub fn turns(&self, id: &str) -> Result<Vec<StoredTurn>> {
        let mut statement = self.conn.prepare(
            "SELECT id, seq, role, blocks, status, input_tokens, output_tokens, created_at \
             FROM turns WHERE conversation_id = ?1 ORDER BY seq",
        )?;
        let rows = statement.query_map([id], |row| {
            let blocks: String = row.get(3)?;
            Ok(StoredTurn {
                id: row.get(0)?,
                seq: row.get(1)?,
                role: TurnRole::from_word(&row.get::<_, String>(2)?),
                blocks: serde_json::from_str(&blocks).unwrap_or_default(),
                status: TurnStatus::from_word(&row.get::<_, String>(4)?),
                input_tokens: row.get(5)?,
                output_tokens: row.get(6)?,
                created_at: row.get(7)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn append_turn(
        &self,
        conversation_id: &str,
        role: TurnRole,
        blocks: &[Block],
        status: TurnStatus,
        tokens: (Option<u64>, Option<u64>),
        now: i64,
    ) -> Result<StoredTurn> {
        let blocks_json = serde_json::to_string(blocks).map_err(|source| {
            AssistantError::Invalid(format!("a turn cannot be written: {source}"))
        })?;
        let seq: i64 = self.conn.query_row(
            "SELECT COALESCE(MAX(seq), 0) + 1 FROM turns WHERE conversation_id = ?1",
            [conversation_id],
            |row| row.get(0),
        )?;
        self.conn.execute(
            "INSERT INTO turns (conversation_id, seq, role, blocks, status, input_tokens, \
             output_tokens, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                conversation_id,
                seq,
                role.word(),
                blocks_json,
                status.word(),
                tokens.0,
                tokens.1,
                now
            ],
        )?;
        let id = self.conn.last_insert_rowid();
        self.conn.execute(
            "UPDATE conversations SET updated_at = ?2 WHERE id = ?1",
            params![conversation_id, now],
        )?;
        Ok(StoredTurn {
            id,
            seq,
            role,
            blocks: blocks.to_vec(),
            status,
            input_tokens: tokens.0,
            output_tokens: tokens.1,
            created_at: now,
        })
    }

    pub fn aliases(&self, id: &str) -> Result<Aliases> {
        let mut statement = self
            .conn
            .prepare("SELECT sender_id, alias FROM pseudonyms WHERE conversation_id = ?1")?;
        let rows = statement.query_map([id], |row| {
            Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?))
        })?;
        let mut pairs = Vec::new();
        for row in rows {
            let (sender, alias) = row?;
            if let Some(number) = alias.strip_prefix('u').and_then(|n| n.parse::<u32>().ok()) {
                pairs.push((sender, number));
            }
        }
        Ok(Aliases::from_pairs(pairs))
    }

    pub fn save_aliases(&self, id: &str, aliases: &Aliases) -> Result<()> {
        for (sender, number) in aliases.pairs() {
            self.conn.execute(
                "INSERT OR IGNORE INTO pseudonyms (conversation_id, alias, sender_id) \
                 VALUES (?1, ?2, ?3)",
                params![id, format!("u{number}"), sender],
            )?;
        }
        Ok(())
    }

    pub fn add_citations(&self, turn_id: i64, found: &[(SourceRef, bool)]) -> Result<()> {
        for (source, verified) in found {
            self.conn.execute(
                "INSERT OR REPLACE INTO citations (turn_id, chat_id, msg_id, verified) \
                 VALUES (?1, ?2, ?3, ?4)",
                params![turn_id, source.chat_id, source.msg_id, verified],
            )?;
        }
        Ok(())
    }

    pub fn citations(&self, turn_id: i64) -> Result<Vec<(SourceRef, bool)>> {
        let mut statement = self.conn.prepare(
            "SELECT chat_id, msg_id, verified FROM citations WHERE turn_id = ?1 \
             ORDER BY chat_id, msg_id",
        )?;
        let rows = statement.query_map([turn_id], |row| {
            Ok((
                SourceRef {
                    chat_id: row.get(0)?,
                    msg_id: row.get(1)?,
                },
                row.get::<_, bool>(2)?,
            ))
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Every message a tool returned in this conversation: the only ones that may be cited.
    pub fn returned_sources(&self, id: &str) -> Result<HashSet<SourceRef>> {
        let mut statement = self.conn.prepare(
            "SELECT DISTINCT c.chat_id, c.msg_id FROM citations c JOIN turns t ON t.id = c.turn_id \
             WHERE t.conversation_id = ?1 AND t.role = 'tool' AND c.verified = 1",
        )?;
        let rows = statement.query_map([id], |row| {
            Ok(SourceRef {
                chat_id: row.get(0)?,
                msg_id: row.get(1)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
}

fn read_info(row: &rusqlite::Row<'_>) -> rusqlite::Result<ConversationInfo> {
    Ok(ConversationInfo {
        id: row.get(0)?,
        title: row.get(1)?,
        profile_id: row.get(2)?,
        model: row.get(3)?,
        created_at: row.get(4)?,
        updated_at: row.get(5)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store() -> ConversationStore {
        ConversationStore::open_in_memory().unwrap()
    }

    #[test]
    fn ids_are_hex_and_checked_before_use_as_a_path() {
        let id = new_id(1);
        assert!(valid_conversation_id(&id));
        assert_ne!(id, new_id(1));
        for bad in ["", "../x", "abc", "zzzzzzzzzzzz", "a/b/c/d/e/f/g/h"] {
            assert!(!valid_conversation_id(bad), "{bad}");
        }
    }

    #[test]
    fn turns_are_numbered_and_come_back_in_order() {
        let store = store();
        let id = store.create("Banks", "demo", "demo", 10).unwrap();
        let first = store
            .append_turn(
                &id,
                TurnRole::User,
                &[Block::text("q")],
                TurnStatus::Ok,
                (None, None),
                11,
            )
            .unwrap();
        let second = store
            .append_turn(
                &id,
                TurnRole::Assistant,
                &[Block::text("a")],
                TurnStatus::Cancelled,
                (Some(5), Some(2)),
                12,
            )
            .unwrap();
        assert_eq!((first.seq, second.seq), (1, 2));
        let turns = store.turns(&id).unwrap();
        assert_eq!(turns.len(), 2);
        assert_eq!(turns[1].status, TurnStatus::Cancelled);
        assert_eq!(turns[1].input_tokens, Some(5));
        assert_eq!(store.get(&id).unwrap().updated_at, 12);
    }

    #[test]
    fn deleting_a_conversation_takes_everything_with_it() {
        let store = store();
        let id = store.create("t", "demo", "demo", 1).unwrap();
        let turn = store
            .append_turn(&id, TurnRole::Tool, &[], TurnStatus::Ok, (None, None), 2)
            .unwrap();
        store
            .add_citations(
                turn.id,
                &[(
                    SourceRef {
                        chat_id: -5,
                        msg_id: 6,
                    },
                    true,
                )],
            )
            .unwrap();
        store
            .save_aliases(&id, &Aliases::from_pairs([(77, 1)]))
            .unwrap();
        store.delete(&id).unwrap();
        for table in ["turns", "citations", "pseudonyms"] {
            let count: i64 = store
                .conn
                .query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0))
                .unwrap();
            assert_eq!(count, 0, "{table}");
        }
        assert!(matches!(
            store.get(&id),
            Err(AssistantError::NoConversation(_))
        ));
        assert!(store.delete(&id).is_err());
    }

    #[test]
    fn only_what_a_tool_returned_counts_as_returned() {
        let store = store();
        let id = store.create("t", "demo", "demo", 1).unwrap();
        let tool = store
            .append_turn(&id, TurnRole::Tool, &[], TurnStatus::Ok, (None, None), 2)
            .unwrap();
        let answer = store
            .append_turn(
                &id,
                TurnRole::Assistant,
                &[],
                TurnStatus::Ok,
                (None, None),
                3,
            )
            .unwrap();
        let real = SourceRef {
            chat_id: 1,
            msg_id: 2,
        };
        let made_up = SourceRef {
            chat_id: 1,
            msg_id: 3,
        };
        store.add_citations(tool.id, &[(real, true)]).unwrap();
        store
            .add_citations(answer.id, &[(real, true), (made_up, false)])
            .unwrap();
        assert_eq!(store.returned_sources(&id).unwrap(), HashSet::from([real]));
        assert_eq!(store.citations(answer.id).unwrap().len(), 2);
    }

    #[test]
    fn the_list_finds_a_conversation_by_title_or_text() {
        let store = store();
        let one = store.create("Banks, week", "demo", "demo", 1).unwrap();
        let two = store.create("Rent", "demo", "demo", 2).unwrap();
        store
            .append_turn(
                &two,
                TurnRole::User,
                &[Block::text("deposit 50%")],
                TurnStatus::Ok,
                (None, None),
                3,
            )
            .unwrap();
        assert_eq!(store.list(None, 10).unwrap().len(), 2);
        assert_eq!(store.list(Some("bank"), 10).unwrap()[0].id, one);
        assert_eq!(store.list(Some("deposit"), 10).unwrap()[0].id, two);
        assert!(store.list(Some("%"), 10).unwrap().len() == 1);
        assert_eq!(store.list(None, 1).unwrap()[0].id, two);
    }

    #[test]
    fn aliases_survive_a_round_trip() {
        let store = store();
        let id = store.create("t", "demo", "demo", 1).unwrap();
        let mut aliases = Aliases::default();
        assert_eq!(aliases.alias(500), "u1");
        assert_eq!(aliases.alias(900), "u2");
        store.save_aliases(&id, &aliases).unwrap();
        let mut back = store.aliases(&id).unwrap();
        assert_eq!(back.alias(900), "u2");
        assert_eq!(back.alias(1), "u3");
    }
}

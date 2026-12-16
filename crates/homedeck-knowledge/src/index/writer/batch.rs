//! What one transaction does with the records of a batch.

use homedeck_chats::record::{DeleteRecord, EditRecord, MessageRecord};
use homedeck_chats::selector::KnownChat;
use homedeck_chats::textnorm::search_key;
use rusqlite::{OptionalExtension, Transaction, params};

use crate::dupes::dup_key;
use crate::topics::TopicSet;

/// SQLite text functions stop at NUL, so it never reaches the file.
pub(super) fn clean(text: &str) -> String {
    text.replace('\0', "")
}

fn has_link(folded: &str) -> bool {
    ["http://", "https://", "t.me/", "www."]
        .iter()
        .any(|mark| folded.contains(mark))
}

/// An edit or a deletion that came before its message.
struct Waiting {
    is_delete: bool,
    ver: i64,
    text: String,
    media_type: Option<String>,
}

pub(super) struct Batch<'a> {
    pub(super) tx: &'a Transaction<'a>,
    pub(super) chat_id: i64,
    pub(super) generation: i64,
    pub(super) topics: Option<&'a TopicSet>,
    pub(super) chat: Option<KnownChat>,
    pub(super) fresh: Vec<i64>,
    pub(super) text_changed: bool,
}

pub(super) fn chat_choice(tx: &Transaction<'_>, chat_id: i64) -> rusqlite::Result<KnownChat> {
    tx.query_row(
        "SELECT title, username, folder FROM chats WHERE chat_id = ?1",
        [chat_id],
        |row| {
            Ok(KnownChat {
                chat_id,
                title: row.get(0)?,
                username: row.get(1)?,
                folder: row.get(2)?,
            })
        },
    )
}

impl Batch<'_> {
    fn pending(&self, msg_id: i64) -> rusqlite::Result<Option<Waiting>> {
        self.tx
            .prepare_cached(
                "SELECT kind, ver, text, media_type FROM pending \
                 WHERE chat_id = ?1 AND msg_id = ?2 AND gen = ?3",
            )?
            .query_row([self.chat_id, msg_id, self.generation], |row| {
                Ok(Waiting {
                    is_delete: row.get::<_, String>(0)? == "delete",
                    ver: row.get(1)?,
                    text: row.get(2)?,
                    media_type: row.get(3)?,
                })
            })
            .optional()
    }

    /// Returns the change in the number of visible messages.
    pub(super) fn message(&mut self, message: &MessageRecord) -> rusqlite::Result<i64> {
        let mut text = clean(&message.text);
        let mut ver = message.edit_date.map_or(0, |date| date.0);
        let mut edited = message.edit_date.is_some();
        let mut deleted = false;
        let mut media_type = message.media.as_ref().map(|media| media.kind.clone());
        let waiting = self.pending(message.msg_id)?;
        if let Some(waiting) = waiting {
            if waiting.is_delete {
                deleted = true;
            } else if waiting.ver >= ver {
                (text, ver, edited) = (waiting.text, waiting.ver, true);
                media_type = waiting.media_type.or(media_type);
            }
            self.tx
                .prepare_cached("DELETE FROM pending WHERE chat_id = ?1 AND msg_id = ?2")?
                .execute([self.chat_id, message.msg_id])?;
        }
        let folded = search_key(&text);
        let values = params![
            self.chat_id,
            message.msg_id,
            message.date.0,
            ver,
            edited,
            deleted,
            message.sender_id,
            message.reply_to_msg_id,
            message.topic_id,
            message.grouped_id,
            message.forwarded,
            message.service,
            media_type,
            has_link(&folded),
            text.chars().count() as i64,
            self.generation,
            text,
            folded,
            dup_key(&folded),
        ];
        let inserted = self
            .tx
            .prepare_cached(
                "INSERT INTO messages (chat_id, msg_id, date, ver, edited, deleted, sender_id, \
                 reply_to, topic_id, grouped_id, forwarded, service, media_type, has_link, \
                 text_len, gen, text, folded, dup_key) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, \
                 ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19) ON CONFLICT (chat_id, msg_id) DO NOTHING",
            )?
            .execute(values)?;
        if inserted > 0 {
            self.fresh.push(message.msg_id);
            self.set_hits(message.msg_id, &folded, text.chars().count())?;
            return Ok(i64::from(!deleted && message.service.is_none()));
        }
        // Met again: a reconcile takes everything anew, otherwise only a later edit counts and
        // a deletion seen before stays.
        let updated = self
            .tx
            .prepare_cached(
                "UPDATE messages SET date = ?3, ver = ?4, edited = ?5, \
                 deleted = CASE WHEN gen = ?16 THEN max(deleted, ?6) ELSE ?6 END, \
                 sender_id = ?7, reply_to = ?8, topic_id = ?9, grouped_id = ?10, \
                 forwarded = ?11, service = ?12, media_type = ?13, has_link = ?14, \
                 text_len = ?15, gen = ?16, text = ?17, \
                 folded = ?18, dup_key = ?19 \
                 WHERE chat_id = ?1 AND msg_id = ?2 AND (gen <> ?16 OR ver < ?4)",
            )?
            .execute(values)?;
        if updated > 0 {
            self.set_hits(message.msg_id, &folded, text.chars().count())?;
        }
        Ok(0)
    }

    fn set_hits(&mut self, msg_id: i64, folded: &str, text_len: usize) -> rusqlite::Result<()> {
        let Some(topics) = self.topics else {
            self.text_changed = true;
            return Ok(());
        };
        let id: i64 = self
            .tx
            .prepare_cached("SELECT id FROM messages WHERE chat_id = ?1 AND msg_id = ?2")?
            .query_row([self.chat_id, msg_id], |row| row.get(0))?;
        self.tx
            .prepare_cached("DELETE FROM topic_hits WHERE message_id = ?1")?
            .execute([id])?;
        let mut insert = self.tx.prepare_cached(
            "INSERT OR IGNORE INTO topic_hits (message_id, topic) VALUES (?1, ?2)",
        )?;
        for topic in topics.matching(self.chat.as_ref(), folded, text_len) {
            insert.execute(params![id, topic])?;
        }
        Ok(())
    }

    fn is_current(&self, msg_id: i64) -> rusqlite::Result<bool> {
        self.tx
            .prepare_cached(
                "SELECT 1 FROM messages WHERE chat_id = ?1 AND msg_id = ?2 AND gen = ?3",
            )?
            .exists([self.chat_id, msg_id, self.generation])
    }

    pub(super) fn edit(&mut self, edit: &EditRecord) -> rusqlite::Result<()> {
        let text = clean(&edit.text);
        let media_type = edit.media.as_ref().map(|media| media.kind.clone());
        if self.is_current(edit.msg_id)? {
            let folded = search_key(&text);
            let updated = self
                .tx
                .prepare_cached(
                    "UPDATE messages SET text = ?1, folded = ?2, ver = ?3, edited = 1, \
                     has_link = ?4, text_len = ?5, media_type = COALESCE(?6, media_type), \
                     dup_key = ?9 WHERE chat_id = ?7 AND msg_id = ?8 AND ver <= ?3",
                )?
                .execute(params![
                    text,
                    folded,
                    edit.edit_date.0,
                    has_link(&folded),
                    text.chars().count() as i64,
                    media_type,
                    self.chat_id,
                    edit.msg_id,
                    dup_key(&folded)
                ])?;
            if updated > 0 {
                self.set_hits(edit.msg_id, &folded, text.chars().count())?;
            }
            return Ok(());
        }
        self.tx
            .prepare_cached(
                "INSERT INTO pending (chat_id, msg_id, kind, ver, text, media_type, gen) \
                 VALUES (?1, ?2, 'edit', ?3, ?4, ?5, ?6) \
                 ON CONFLICT (chat_id, msg_id) DO UPDATE SET kind = 'edit', ver = excluded.ver, \
                 text = excluded.text, media_type = excluded.media_type, gen = excluded.gen \
                 WHERE pending.gen <> excluded.gen \
                 OR (pending.kind = 'edit' AND pending.ver <= excluded.ver)",
            )?
            .execute(params![
                self.chat_id,
                edit.msg_id,
                edit.edit_date.0,
                text,
                media_type,
                self.generation
            ])?;
        Ok(())
    }

    pub(super) fn delete(&self, delete: &DeleteRecord) -> rusqlite::Result<i64> {
        let mut change = 0;
        for msg_id in &delete.msg_ids {
            if self.is_current(*msg_id)? {
                let hidden = self
                    .tx
                    .prepare_cached(
                        "UPDATE messages SET deleted = 1 \
                         WHERE chat_id = ?1 AND msg_id = ?2 AND deleted = 0 \
                         RETURNING service IS NULL",
                    )?
                    .query_row([self.chat_id, *msg_id], |row| row.get::<_, bool>(0))
                    .optional()?;
                change -= i64::from(hidden == Some(true));
                continue;
            }
            self.tx
                .prepare_cached(
                    "INSERT INTO pending (chat_id, msg_id, kind, ver, text, gen) \
                     VALUES (?1, ?2, 'delete', 0, '', ?3) \
                     ON CONFLICT (chat_id, msg_id) DO UPDATE SET kind = 'delete', ver = 0, \
                     text = '', media_type = NULL, gen = excluded.gen",
                )?
                .execute([self.chat_id, *msg_id, self.generation])?;
        }
        Ok(change)
    }
}

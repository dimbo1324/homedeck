use rusqlite::{OptionalExtension, params};

use super::{Result, UserData};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Label {
    Useful,
    Noise,
}

impl Label {
    fn as_str(self) -> &'static str {
        match self {
            Self::Useful => "useful",
            Self::Noise => "noise",
        }
    }

    fn parse(text: &str) -> Self {
        if text == "noise" {
            Self::Noise
        } else {
            Self::Useful
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LabelRow {
    pub chat_id: i64,
    pub msg_id: i64,
    pub label: Label,
    pub topic: Option<String>,
    pub created_at: i64,
}

impl UserData {
    /// One label per message: setting it again replaces the earlier one.
    pub fn set_label(
        &mut self,
        chat_id: i64,
        msg_id: i64,
        label: Label,
        topic: Option<&str>,
        now: i64,
    ) -> Result<()> {
        self.conn.execute(
            "INSERT INTO labels (chat_id, msg_id, label, topic, created_at) \
             VALUES (?1, ?2, ?3, ?4, ?5) ON CONFLICT (chat_id, msg_id) DO UPDATE SET \
             label = excluded.label, topic = excluded.topic, created_at = excluded.created_at",
            params![chat_id, msg_id, label.as_str(), topic, now],
        )?;
        Ok(())
    }

    /// `true` when there was a label to remove.
    pub fn clear_label(&mut self, chat_id: i64, msg_id: i64) -> Result<bool> {
        Ok(self.conn.execute(
            "DELETE FROM labels WHERE chat_id = ?1 AND msg_id = ?2",
            [chat_id, msg_id],
        )? > 0)
    }

    pub fn label(&self, chat_id: i64, msg_id: i64) -> Result<Option<LabelRow>> {
        Ok(self
            .conn
            .query_row(
                "SELECT chat_id, msg_id, label, topic, created_at FROM labels \
                 WHERE chat_id = ?1 AND msg_id = ?2",
                [chat_id, msg_id],
                |row| {
                    Ok(LabelRow {
                        chat_id: row.get(0)?,
                        msg_id: row.get(1)?,
                        label: Label::parse(&row.get::<_, String>(2)?),
                        topic: row.get(3)?,
                        created_at: row.get(4)?,
                    })
                },
            )
            .optional()?)
    }

    /// The labels of one kind and, when given, of one topic; the newest first.
    pub fn labels(&self, label: Option<Label>, topic: Option<&str>) -> Result<Vec<LabelRow>> {
        let mut statement = self.conn.prepare(
            "SELECT chat_id, msg_id, label, topic, created_at FROM labels \
             WHERE (?1 IS NULL OR label = ?1) AND (?2 IS NULL OR topic = ?2) \
             ORDER BY created_at DESC, chat_id, msg_id",
        )?;
        Ok(statement
            .query_map(params![label.map(Label::as_str), topic], |row| {
                Ok(LabelRow {
                    chat_id: row.get(0)?,
                    msg_id: row.get(1)?,
                    label: Label::parse(&row.get::<_, String>(2)?),
                    topic: row.get(3)?,
                    created_at: row.get(4)?,
                })
            })?
            .collect::<rusqlite::Result<_>>()?)
    }
}

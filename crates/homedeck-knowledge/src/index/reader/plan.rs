//! How the rows to look at are found.

use rusqlite::types::Value;

use super::types::SHORT_SCAN_ROWS;
use crate::query::Compiled;

pub(crate) enum Plan {
    /// Few enough messages in the chats and dates asked for: look at all of them.
    Scan,
    /// Through the trigram index.
    Index(String),
    /// The newest rows only.
    Window,
}

pub(crate) struct Source {
    pub from: String,
    pub condition: String,
    pub params: Vec<Value>,
}

/// The rows of `source`, one per fingerprint: the earliest.
pub(super) fn without_duplicates(source: Source) -> Source {
    Source {
        from: format!(
            "(SELECT id, date, msg_id, chat_id, dup_key FROM (SELECT m.id, m.date, m.msg_id, \
             m.chat_id, m.dup_key, ROW_NUMBER() OVER (PARTITION BY m.dup_key \
             ORDER BY m.date, m.msg_id, m.chat_id) AS place FROM {} WHERE {}) \
             WHERE dup_key IS NULL OR place = 1) m",
            source.from, source.condition
        ),
        condition: "1".to_string(),
        params: source.params,
    }
}

pub(crate) fn source(plan: &Plan, compiled: &Compiled) -> Source {
    match plan {
        Plan::Scan => Source {
            from: "messages m".to_string(),
            condition: compiled.condition.clone(),
            params: compiled.params.clone(),
        },
        // CROSS JOIN keeps SQLite from turning the order of the two tables around.
        Plan::Index(phrases) => Source {
            from: "fts CROSS JOIN messages m ON m.id = fts.rowid".to_string(),
            condition: format!("fts MATCH ? AND ({})", compiled.condition),
            params: [Value::from(phrases.clone())]
                .into_iter()
                .chain(compiled.params.iter().cloned())
                .collect(),
        },
        Plan::Window => Source {
            from: format!(
                "(SELECT * FROM messages m WHERE {} ORDER BY m.date DESC, m.msg_id DESC, \
                 m.chat_id DESC LIMIT {SHORT_SCAN_ROWS}) m",
                compiled.range
            ),
            condition: compiled.condition.clone(),
            params: compiled
                .range_params
                .iter()
                .chain(&compiled.params)
                .cloned()
                .collect(),
        },
    }
}

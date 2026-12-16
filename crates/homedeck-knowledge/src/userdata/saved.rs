use rusqlite::{OptionalExtension, Row, params};
use serde_json::Value;

use super::{Result, UserData, UserDataError};
use crate::ids::new_id;
use crate::query::MAX_QUERY_CHARS;

const MAX_TITLE_CHARS: usize = 200;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SavedQuery {
    pub id: String,
    pub title: String,
    pub query: String,
    /// What the window adds to the text, such as a chat or a period: a JSON object.
    pub filters: Value,
    pub created_at: i64,
}

fn read(row: &Row<'_>) -> rusqlite::Result<SavedQuery> {
    let filters: String = row.get(3)?;
    Ok(SavedQuery {
        id: row.get(0)?,
        title: row.get(1)?,
        query: row.get(2)?,
        filters: serde_json::from_str(&filters).unwrap_or(Value::Object(Default::default())),
        created_at: row.get(4)?,
    })
}

fn check(title: &str, query: &str, filters: &Value) -> Result<()> {
    if title.trim().is_empty() || title.chars().count() > MAX_TITLE_CHARS {
        return Err(UserDataError::Invalid(
            "a title is 1 to 200 characters".to_string(),
        ));
    }
    if query.trim().is_empty() || query.chars().count() > MAX_QUERY_CHARS {
        return Err(UserDataError::Invalid(format!(
            "a saved query is 1 to {MAX_QUERY_CHARS} characters"
        )));
    }
    if !filters.is_object() {
        return Err(UserDataError::Invalid(
            "filters are a JSON object".to_string(),
        ));
    }
    Ok(())
}

impl UserData {
    pub fn save_query(
        &mut self,
        title: &str,
        query: &str,
        filters: &Value,
        now: i64,
    ) -> Result<SavedQuery> {
        check(title, query, filters)?;
        let id = new_id();
        self.conn.execute(
            "INSERT INTO saved_queries (id, title, query, filters, created_at) \
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![id, title.trim(), query, filters.to_string(), now],
        )?;
        self.saved_query(&id)?.ok_or(UserDataError::NotFound)
    }

    pub fn update_saved_query(
        &mut self,
        id: &str,
        title: &str,
        query: &str,
        filters: &Value,
    ) -> Result<SavedQuery> {
        check(title, query, filters)?;
        let changed = self.conn.execute(
            "UPDATE saved_queries SET title = ?2, query = ?3, filters = ?4 WHERE id = ?1",
            params![id, title.trim(), query, filters.to_string()],
        )?;
        if changed == 0 {
            return Err(UserDataError::NotFound);
        }
        self.saved_query(id)?.ok_or(UserDataError::NotFound)
    }

    pub fn delete_saved_query(&mut self, id: &str) -> Result<bool> {
        Ok(self
            .conn
            .execute("DELETE FROM saved_queries WHERE id = ?1", [id])?
            > 0)
    }

    pub fn saved_query(&self, id: &str) -> Result<Option<SavedQuery>> {
        Ok(self
            .conn
            .query_row(
                "SELECT id, title, query, filters, created_at FROM saved_queries WHERE id = ?1",
                [id],
                read,
            )
            .optional()?)
    }

    /// Newest first.
    pub fn saved_queries(&self) -> Result<Vec<SavedQuery>> {
        let mut statement = self.conn.prepare(
            "SELECT id, title, query, filters, created_at FROM saved_queries \
             ORDER BY created_at DESC, id",
        )?;
        Ok(statement
            .query_map([], read)?
            .collect::<rusqlite::Result<_>>()?)
    }
}

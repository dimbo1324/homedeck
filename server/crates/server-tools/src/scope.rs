//! Naming chats: a model or a person says `@uy_bancos`, a title, a library name or a number;
//! the database knows ids.

use server_db::PgPool;
use server_db::chats::normalize_reference;

use crate::context::Access;
use crate::error::{Result, ToolError};
use crate::privacy;

const MAX_MATCHES: i64 = 20;

pub(crate) fn escape_like(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if matches!(c, '\\' | '%' | '_') {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// Every chat a reference may mean: a numeric id (also without the `-100` prefix), a
/// `@username` or link, an exact title or library name, else a part of a title.
pub async fn resolve_chat(pool: &PgPool, reference: &str) -> Result<Vec<i64>> {
    let trimmed = reference.trim();
    if trimmed.is_empty() {
        return Err(ToolError::invalid(
            "a chat is named by an id, a @username or a title",
        ));
    }
    if let Ok(number) = trimmed.parse::<i64>() {
        let mut candidates = vec![number];
        candidates.extend(format!("-100{}", number.unsigned_abs()).parse::<i64>().ok());
        let rows: Vec<(i64,)> =
            sqlx::query_as("SELECT chat_id FROM chats WHERE chat_id = ANY($1) ORDER BY chat_id")
                .bind(candidates)
                .fetch_all(pool)
                .await?;
        return if rows.is_empty() {
            Err(ToolError::not_found(format!(
                "chat {number} is not in the archive"
            )))
        } else {
            Ok(rows.into_iter().map(|(id,)| id).collect())
        };
    }
    let username = normalize_reference(trimmed);
    let name = trimmed.trim_start_matches('@').to_lowercase();
    let exact: Vec<(i64,)> = sqlx::query_as(
        "SELECT DISTINCT c.chat_id FROM chats c
         LEFT JOIN library_entries l ON l.chat_id = c.chat_id
         WHERE lower(c.username) = $1 OR lower(c.title) = $2 OR lower(l.name) = $2
         ORDER BY c.chat_id LIMIT $3",
    )
    .bind(&username)
    .bind(&name)
    .bind(MAX_MATCHES)
    .fetch_all(pool)
    .await?;
    if !exact.is_empty() {
        return Ok(exact.into_iter().map(|(id,)| id).collect());
    }
    let pattern = format!("%{}%", escape_like(&name));
    let partial: Vec<(i64,)> = sqlx::query_as(
        "SELECT DISTINCT c.chat_id FROM chats c
         LEFT JOIN library_entries l ON l.chat_id = c.chat_id
         WHERE lower(c.title) LIKE $1 OR lower(c.username) LIKE $1 OR lower(l.name) LIKE $1
         ORDER BY c.chat_id LIMIT $2",
    )
    .bind(&pattern)
    .bind(MAX_MATCHES)
    .fetch_all(pool)
    .await?;
    if partial.is_empty() {
        return Err(ToolError::not_found(format!(
            "no chat matches `{}`; list_sources shows what is available",
            privacy::label(trimmed)
        )));
    }
    Ok(partial.into_iter().map(|(id,)| id).collect())
}

/// The union of what each reference means, and of the chats carrying any of `tags`.
pub async fn resolve_chats_and_tags(
    pool: &PgPool,
    chats: &[String],
    tags: &[String],
) -> Result<Option<Vec<i64>>> {
    if chats.is_empty() && tags.is_empty() {
        return Ok(None);
    }
    let mut ids = Vec::new();
    for reference in chats {
        ids.extend(resolve_chat(pool, reference).await?);
    }
    if !tags.is_empty() {
        let tagged = server_db::chats::ids_with_tags(pool, tags).await?;
        if tagged.is_empty() && chats.is_empty() {
            return Err(ToolError::not_found("no chat carries those tags"));
        }
        ids.extend(tagged);
    }
    ids.sort_unstable();
    ids.dedup();
    Ok(Some(ids))
}

/// The access a call has once the chats it asked for are taken into account.
pub async fn narrowed_access(
    access: &Access,
    pool: &PgPool,
    chats: &[String],
    tags: &[String],
) -> Result<Access> {
    Ok(match resolve_chats_and_tags(pool, chats, tags).await? {
        Some(ids) => access.narrow(ids),
        None => access.clone(),
    })
}

/// The one chat a reference names; several matches are an error that lists them.
pub async fn resolve_one_chat(pool: &PgPool, reference: &str) -> Result<i64> {
    let ids = resolve_chat(pool, reference).await?;
    match ids.as_slice() {
        [only] => Ok(*only),
        many => Err(ToolError::invalid(format!(
            "`{}` matches {} chats ({}); use the chat id",
            privacy::label(reference),
            many.len(),
            many.iter()
                .take(5)
                .map(i64::to_string)
                .collect::<Vec<_>>()
                .join(", ")
        ))),
    }
}

#[cfg(test)]
mod tests;

//! The names a query uses that only the database can resolve: `chat:` takes an id, a
//! `@username`, a title or a library name.

use std::collections::HashMap;

use knowledge_core::query::{Expr, FilterName, Query};
use server_db::PgPool;

use crate::error::Result;
use crate::scope::resolve_chat;

fn collect(expr: &Expr, out: &mut Vec<String>) {
    match expr {
        Expr::Filter {
            name: FilterName::Chat,
            value,
            ..
        } => out.push(value.clone()),
        Expr::And(items) | Expr::Or(items) => items.iter().for_each(|item| collect(item, out)),
        Expr::Not(inner) => collect(inner, out),
        Expr::Text(_) | Expr::Filter { .. } => {}
    }
}

/// Every `chat:` value of the query, mapped to the chats it means. A value that matches no
/// chat is an error here, before any SQL is built.
pub(crate) async fn chat_filters(
    pool: &PgPool,
    query: &Query,
) -> Result<HashMap<String, Vec<i64>>> {
    let mut values = Vec::new();
    query
        .terms
        .iter()
        .for_each(|term| collect(term, &mut values));
    values.sort();
    values.dedup();
    let mut resolved = HashMap::new();
    for value in values {
        let ids = resolve_chat(pool, &value).await?;
        resolved.insert(value, ids);
    }
    Ok(resolved)
}

#[cfg(test)]
mod tests;

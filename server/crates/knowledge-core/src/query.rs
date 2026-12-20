//! The query language (spec F-SR-2): words, "phrases", `-exclusions`, `OR`, brackets and
//! filters (`chat:`, `from:`, `since:`, `until:`, `on:`, `period:`, `has:`, `is:`, `topic:`,
//! `lang:`, `len:`). The parser is homedeck-knowledge's, so the desktop and the server read
//! a query the same way; compiling it to SQL is the server's own (see `server-tools`).

pub use homedeck_knowledge::query::{Expr, FilterName, MAX_QUERY_CHARS, Query, QueryError};

/// The plain words and phrases of a query, without filters and exclusions: what a snippet
/// highlights and what the semantic half of a hybrid search embeds.
pub fn positive_text(query: &Query) -> Vec<String> {
    let mut out = Vec::new();
    for term in &query.terms {
        collect_positive(term, &mut out);
    }
    out
}

fn collect_positive(expr: &Expr, out: &mut Vec<String>) {
    match expr {
        Expr::Text(text) => out.push(text.clone()),
        Expr::And(items) | Expr::Or(items) => {
            for item in items {
                collect_positive(item, out);
            }
        }
        Expr::Not(_) | Expr::Filter { .. } => {}
    }
}

/// The filters of a query, in order, with their raw values.
pub fn filters(query: &Query) -> Vec<(FilterName, String)> {
    let mut out = Vec::new();
    for term in &query.terms {
        collect_filters(term, &mut out);
    }
    out
}

fn collect_filters(expr: &Expr, out: &mut Vec<(FilterName, String)>) {
    match expr {
        Expr::Filter { name, value, .. } => out.push((*name, value.clone())),
        Expr::And(items) | Expr::Or(items) => {
            for item in items {
                collect_filters(item, out);
            }
        }
        Expr::Not(inner) => collect_filters(inner, out),
        Expr::Text(_) => {}
    }
}

#[cfg(test)]
mod tests;

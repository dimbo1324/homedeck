//! A query as SQL over `messages m`, with numbered binds.
//!
//! A [`Fragment`] is SQL text and the values it binds, kept apart until it is pushed into a
//! `sqlx::QueryBuilder`. That is what lets one condition serve three different statements (the
//! keyword list, the trigram list and the vector list of a hybrid search) without being built
//! three times or its binds renumbered by hand. Nothing a person typed ever becomes SQL text:
//! it is always a bound value.

mod compile;
mod request;
mod resolve;

use jiff::Timestamp;
use sqlx::{Postgres, QueryBuilder};

pub(crate) use compile::{CompileInput, compile};
pub(crate) use request::{RequestFilter, request_fragment};
pub(crate) use resolve::chat_filters;

#[derive(Debug, Clone)]
pub(crate) enum Bind {
    Int(i64),
    Ints(Vec<i64>),
    Text(String),
    Texts(Vec<String>),
    Time(Timestamp),
}

#[derive(Debug, Clone)]
enum Part {
    Sql(String),
    Bind(Bind),
}

#[derive(Debug, Clone, Default)]
pub(crate) struct Fragment {
    parts: Vec<Part>,
}

impl Fragment {
    pub(crate) fn sql(text: impl Into<String>) -> Self {
        Self {
            parts: vec![Part::Sql(text.into())],
        }
    }

    pub(crate) fn truth() -> Self {
        Self::sql("TRUE")
    }

    pub(crate) fn text(mut self, sql: &str) -> Self {
        self.parts.push(Part::Sql(sql.to_string()));
        self
    }

    pub(crate) fn bind(mut self, bind: Bind) -> Self {
        self.parts.push(Part::Bind(bind));
        self
    }

    pub(crate) fn then(mut self, other: Fragment) -> Self {
        self.parts.extend(other.parts);
        self
    }

    fn join(items: Vec<Fragment>, glue: &str, empty: &str) -> Self {
        if items.is_empty() {
            return Self::sql(empty);
        }
        let mut out = Self::sql("(");
        for (index, item) in items.into_iter().enumerate() {
            if index > 0 {
                out = out.text(glue);
            }
            out = out.then(item);
        }
        out.text(")")
    }

    pub(crate) fn all(items: Vec<Fragment>) -> Self {
        Self::join(items, " AND ", "TRUE")
    }

    pub(crate) fn any(items: Vec<Fragment>) -> Self {
        Self::join(items, " OR ", "FALSE")
    }

    /// `NOT`, where a missing value (a message without a sender, a text) counts as "not
    /// matching" and so is kept rather than dropped by SQL's three-valued logic.
    pub(crate) fn not(self) -> Self {
        Self::sql("NOT COALESCE(").then(self).text(", FALSE)")
    }

    pub(crate) fn push_into(&self, builder: &mut QueryBuilder<Postgres>) {
        for part in &self.parts {
            match part {
                Part::Sql(sql) => {
                    builder.push(sql);
                }
                Part::Bind(Bind::Int(value)) => {
                    builder.push_bind(*value);
                }
                Part::Bind(Bind::Ints(values)) => {
                    builder.push_bind(values.clone());
                }
                Part::Bind(Bind::Text(value)) => {
                    builder.push_bind(value.clone());
                }
                Part::Bind(Bind::Texts(values)) => {
                    builder.push_bind(values.clone());
                }
                Part::Bind(Bind::Time(value)) => {
                    builder.push_bind(server_db::to_db(*value));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests;

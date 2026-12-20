//! The filters of a question as SQL: the query text, the caller's access, the period and the
//! kinds of message, built once for every statement that needs them.

use knowledge_core::period::Period;
use knowledge_core::query::{self, Query};

use crate::context::{Access, ToolContext};
use crate::error::{Result, ToolError};
use crate::pg_query::{self, CompileInput, Fragment, RequestFilter};

pub(crate) struct FilterSpec<'a> {
    pub query: &'a str,
    pub period: Option<&'a Period>,
    pub access: &'a Access,
    pub types: &'a [String],
}

pub(crate) struct Built {
    pub strict: Fragment,
    pub relaxed: Fragment,
    pub has_text: bool,
    /// The query's words and phrases (search keys), without filters and exclusions.
    pub positive: Vec<String>,
    /// Periods written inside the query (`period:`, `on:`), for the answer's label.
    pub periods: Vec<String>,
}

impl Built {
    /// The words as one websearch query for ranking: every word and phrase quoted.
    pub(crate) fn rank_query(&self) -> String {
        self.positive
            .iter()
            .map(|text| format!("\"{}\"", text.replace('"', "")))
            .collect::<Vec<_>>()
            .join(" ")
    }

    pub(crate) fn semantic_text(&self) -> String {
        self.positive.join(" ")
    }

    /// Words and phrases a snippet is centred on: each phrase, then each of its words.
    pub(crate) fn needles(&self) -> Vec<String> {
        let mut needles = Vec::new();
        for text in &self.positive {
            needles.push(text.clone());
            needles.extend(text.split_whitespace().map(str::to_string));
        }
        needles.dedup();
        needles
    }
}

pub(crate) async fn build(ctx: &ToolContext, spec: FilterSpec<'_>) -> Result<Built> {
    let parsed = Query::parse(spec.query)
        .map_err(|error| ToolError::invalid(format!("the query is not valid: {error}")))?;
    let chats = pg_query::chat_filters(&ctx.env.pool, &parsed).await?;
    let compiled = pg_query::compile(
        &parsed,
        &CompileInput {
            now: ctx.now,
            zone: &ctx.env.zone,
            chats: &chats,
        },
    )
    .map_err(|error| ToolError::invalid(format!("the query is not valid: {error}")))?;
    let request = pg_query::request_fragment(&RequestFilter {
        access: spec.access,
        period: spec.period,
        types: spec.types,
    })?;
    Ok(Built {
        strict: Fragment::all(vec![request.clone(), compiled.strict]),
        relaxed: Fragment::all(vec![request, compiled.relaxed]),
        has_text: compiled.has_text,
        positive: query::positive_text(&parsed),
        periods: compiled.periods,
    })
}

#[cfg(test)]
mod tests;

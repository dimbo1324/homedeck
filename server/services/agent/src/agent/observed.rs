//! What the agent's processes say about how they ended: identifiers, never the text of a
//! question, an answer or a tool's arguments.

use std::fmt;
use std::future::Future;

use server_common::api::AskResponse;
use server_common::logging::{note, observe};
use server_common::process;

use crate::error::AgentError;

struct Reason(AgentError);

impl fmt::Display for Reason {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.0.reason())
    }
}

pub(super) async fn ask<F>(work: F) -> Result<AskResponse, AgentError>
where
    F: Future<Output = Result<AskResponse, AgentError>>,
{
    observe(process!("agent.ask"), async { work.await.map_err(Reason) })
        .await
        .map_err(|reason| reason.0)
}

pub(super) fn note_answer(answer_id: i64) {
    note("answer_id", answer_id);
}

pub(super) fn note_conversation(conversation_id: &str) {
    note("conversation", conversation_id);
}

pub(super) struct Answered<'a> {
    pub tool_calls: usize,
    pub citations: usize,
    pub unverified: usize,
    pub alias: &'a str,
}

pub(super) fn note_answered(answered: &Answered<'_>) {
    note("tool_calls", answered.tool_calls);
    note("citations", answered.citations);
    note("unverified", answered.unverified);
    note("alias", answered.alias);
}

pub(super) fn note_cached(citations: usize) {
    note("cached", true);
    note("citations", citations);
}

#[cfg(test)]
mod tests;

//! What the tools' processes say about how they ended: identifiers and counts, never the
//! arguments of a call or the words of an error, which may quote what a person wrote.

use std::fmt;
use std::future::Future;

use server_common::logging::observe;
use tracing::Span;

use crate::error::{Result, ToolError};

struct Reason(ToolError);

impl fmt::Display for Reason {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.0.code())
    }
}

pub(crate) async fn observed<T>(span: Span, work: impl Future<Output = Result<T>>) -> Result<T> {
    observe(span, async { work.await.map_err(Reason) })
        .await
        .map_err(|reason| reason.0)
}

#[cfg(test)]
mod tests;

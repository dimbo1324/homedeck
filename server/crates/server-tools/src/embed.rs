//! The query's vector: the enricher embeds it over core NATS request-reply (`rpc.embed`), so
//! the search and the stored vectors always come from the same model.

use std::time::Duration;

use server_common::bus::Bus;
use server_common::events::{EmbedKind, EmbedReply, EmbedRequest};
use server_common::subjects;

use crate::error::{Result, ToolError};

pub const EMBED_TIMEOUT: Duration = Duration::from_secs(10);
const MAX_QUERY_CHARS: usize = 2000;

/// One query embedded; an enricher that is down, slow or answers with the wrong shape is
/// [`ToolError::Unavailable`], which the search turns into a keyword-only result.
pub async fn embed_query(bus: &Bus, text: &str) -> Result<Vec<f32>> {
    let request = EmbedRequest {
        texts: vec![text.chars().take(MAX_QUERY_CHARS).collect()],
        kind: EmbedKind::Query,
    };
    let reply: EmbedReply = bus
        .request(subjects::RPC_EMBED, &request, EMBED_TIMEOUT)
        .await
        .map_err(|error| {
            tracing::warn!(%error, "the enricher did not embed the query");
            ToolError::unavailable("the embedding service did not answer")
        })?;
    if reply.error.is_some() {
        tracing::warn!("the enricher refused to embed the query");
        return Err(ToolError::unavailable(
            "the embedding service could not embed the query",
        ));
    }
    let vector = reply
        .vectors
        .into_iter()
        .next()
        .ok_or_else(|| ToolError::unavailable("the embedding service returned no vector"))?;
    if vector.len() != server_db::vector::DIM {
        tracing::warn!(
            dim = vector.len(),
            "the query vector has an unexpected size"
        );
        return Err(ToolError::unavailable(
            "the embedding service returned a vector of the wrong size",
        ));
    }
    Ok(vector)
}

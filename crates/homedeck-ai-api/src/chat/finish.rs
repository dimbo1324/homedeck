//! The part of a streamed answer both providers share: drive the reader, honour the token.

use std::io::BufRead;

use homedeck_ai::error::AiError;
use homedeck_core::CancellationToken;

use super::sse::{SseEvent, StreamEnd, StreamError, read_events};

pub(crate) const MALFORMED: &str = "malformed event";
pub(crate) const PROVIDER_ERROR: &str = "the provider reported an error";

/// Feeds events to `handle` until the stream ends. A cancellation is an [`AiError::Cancelled`];
/// the caller has already shown the text that arrived.
pub(crate) fn drive<R: BufRead>(
    provider: &str,
    reader: R,
    cancel: &CancellationToken,
    handle: impl FnMut(SseEvent) -> Result<bool, String>,
) -> Result<StreamEnd, AiError> {
    match read_events(reader, cancel, handle) {
        Ok(StreamEnd::Cancelled) => Err(AiError::Cancelled),
        Ok(end) => Ok(end),
        Err(StreamError::Read) => Err(AiError::Transport {
            provider: provider.to_string(),
            kind: "the stream was cut".to_string(),
        }),
        Err(StreamError::Handler(kind)) if kind == MALFORMED => Err(AiError::Malformed {
            provider: provider.to_string(),
        }),
        Err(StreamError::Handler(kind)) => Err(AiError::Transport {
            provider: provider.to_string(),
            kind,
        }),
    }
}

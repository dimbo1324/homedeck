//! JetStream consumer depths for `/status` and `/media`.

use std::time::Duration;

use futures::future::join_all;
use server_common::api::QueueDepth;
use server_common::bus::Bus;
use server_common::subjects::{self, consumers};

const TIMEOUT: Duration = Duration::from_secs(5);

/// Every durable consumer the stack creates, with the stream it reads.
pub(crate) const ALL: [(&str, &str); 14] = [
    (subjects::STREAM_MSG.name, consumers::ENRICHER_MSG),
    (subjects::STREAM_ENRICH.name, consumers::ENRICHER_ENRICH),
    (subjects::STREAM_JOBS.name, consumers::ENRICHER_JOBS),
    (subjects::STREAM_MSG.name, consumers::ANALYTICS_MSG),
    (subjects::STREAM_ENRICH.name, consumers::ANALYTICS_ENRICH),
    (subjects::STREAM_JOBS.name, consumers::ANALYTICS_JOBS),
    (subjects::STREAM_ENRICH.name, consumers::INDEXER_ENRICH),
    (subjects::STREAM_JOBS.name, consumers::INDEXER_JOBS),
    (subjects::STREAM_MEDIA.name, consumers::TRANSCRIBER),
    (subjects::STREAM_MEDIA.name, consumers::VISION),
    (subjects::STREAM_LINK.name, consumers::LINKER),
    (subjects::STREAM_JOBS.name, consumers::AGENT_JOBS),
    (subjects::STREAM_DIGEST.name, consumers::BOT_DIGEST),
    (subjects::STREAM_ALERT.name, consumers::BOT_ALERT),
];

pub(crate) const MEDIA: [(&str, &str); 3] = [
    (subjects::STREAM_MEDIA.name, consumers::TRANSCRIBER),
    (subjects::STREAM_MEDIA.name, consumers::VISION),
    (subjects::STREAM_LINK.name, consumers::LINKER),
];

/// The depth of each consumer that exists; one that has not been created yet (its service
/// has not started) is left out.
pub(crate) async fn depths(bus: &Bus, wanted: &[(&str, &str)]) -> Vec<QueueDepth> {
    let jetstream = bus.jetstream();
    let lookups = wanted.iter().map(|(stream, durable)| async move {
        let handle = jetstream.get_stream(*stream).await.ok()?;
        let info = handle.consumer_info(*durable).await.ok()?;
        Some(QueueDepth {
            stream: (*stream).to_string(),
            consumer: (*durable).to_string(),
            pending: info.num_pending,
            ack_pending: u64::try_from(info.num_ack_pending).unwrap_or(0),
            redelivered: u64::try_from(info.num_redelivered).unwrap_or(0),
        })
    });
    match tokio::time::timeout(TIMEOUT, join_all(lookups)).await {
        Ok(results) => results.into_iter().flatten().collect(),
        Err(_) => {
            tracing::warn!("JetStream did not answer the consumer queries in time");
            Vec::new()
        }
    }
}

#[cfg(test)]
mod tests;

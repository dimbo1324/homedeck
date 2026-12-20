use std::collections::HashSet;

use server_common::subjects::{self, consumers};

use super::{ALL, MEDIA};

#[test]
fn every_durable_consumer_is_listed_once_with_a_real_stream() {
    let durables: HashSet<&str> = ALL.iter().map(|(_, durable)| *durable).collect();
    assert_eq!(durables.len(), ALL.len());
    let streams: HashSet<&str> = subjects::ALL_STREAMS.iter().map(|spec| spec.name).collect();
    for (stream, durable) in ALL {
        assert!(streams.contains(stream), "{durable} reads {stream}");
    }
}

#[test]
fn the_list_covers_the_consumers_the_services_create() {
    let listed: HashSet<&str> = ALL.iter().map(|(_, durable)| *durable).collect();
    for durable in [
        consumers::ENRICHER_MSG,
        consumers::ANALYTICS_JOBS,
        consumers::INDEXER_ENRICH,
        consumers::TRANSCRIBER,
        consumers::VISION,
        consumers::LINKER,
        consumers::AGENT_JOBS,
        consumers::BOT_DIGEST,
        consumers::BOT_ALERT,
    ] {
        assert!(listed.contains(durable), "{durable}");
    }
}

#[test]
fn the_media_view_is_a_subset_of_the_full_list() {
    for pair in MEDIA {
        assert!(ALL.contains(&pair));
    }
    assert_eq!(MEDIA.len(), 3);
}

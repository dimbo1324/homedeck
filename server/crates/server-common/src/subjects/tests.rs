use std::collections::HashSet;

use super::*;

fn prefix(pattern: &str) -> &str {
    pattern.strip_suffix(".>").unwrap_or(pattern)
}

fn stream_of(subject: &str) -> Vec<&'static str> {
    ALL_STREAMS
        .iter()
        .filter(|spec| {
            spec.subjects
                .iter()
                .any(|pattern| subject.starts_with(&format!("{}.", prefix(pattern))))
        })
        .map(|spec| spec.name)
        .collect()
}

#[test]
fn every_stream_and_subject_pattern_is_unique() {
    let names: HashSet<&str> = ALL_STREAMS.iter().map(|spec| spec.name).collect();
    assert_eq!(names.len(), ALL_STREAMS.len());
    let patterns: Vec<&str> = ALL_STREAMS
        .iter()
        .flat_map(|spec| spec.subjects.iter().copied())
        .collect();
    let unique: HashSet<&str> = patterns.iter().copied().collect();
    assert_eq!(unique.len(), patterns.len());
}

#[test]
fn consumer_names_are_unique() {
    let names = [
        consumers::ENRICHER_MSG,
        consumers::ENRICHER_ENRICH,
        consumers::ENRICHER_JOBS,
        consumers::ANALYTICS_MSG,
        consumers::ANALYTICS_ENRICH,
        consumers::ANALYTICS_JOBS,
        consumers::INDEXER_ENRICH,
        consumers::INDEXER_JOBS,
        consumers::TRANSCRIBER,
        consumers::VISION,
        consumers::LINKER,
        consumers::AGENT_JOBS,
        consumers::BOT_DIGEST,
        consumers::BOT_ALERT,
    ];
    let unique: HashSet<&str> = names.iter().copied().collect();
    assert_eq!(unique.len(), names.len());
}

#[test]
fn every_stream_subject_belongs_to_exactly_one_stream() {
    let concrete = [
        msg_ingested(5),
        msg_edited(5),
        msg_deleted(5),
        MEDIA_VOICE.to_string(),
        MEDIA_VIDEO_NOTE.to_string(),
        MEDIA_AUDIO.to_string(),
        MEDIA_PHOTO.to_string(),
        MEDIA_DOCUMENT.to_string(),
        LINK_FOUND.to_string(),
        enrich_done("link"),
        ENRICH_TRANSCRIPT.to_string(),
        ENRICH_OCR.to_string(),
        ENRICH_VISION.to_string(),
        ENRICH_DOCUMENT.to_string(),
        ENRICH_LINK.to_string(),
        ENRICH_EMBEDDING.to_string(),
        ENRICH_RELEVANCE.to_string(),
        ENRICH_FAILED.to_string(),
        DIGEST_DRAFT.to_string(),
        DIGEST_APPROVED.to_string(),
        DIGEST_PUBLISHED.to_string(),
        DIGEST_REJECTED.to_string(),
        alert("warning"),
        JOB_DIGEST_BUILD.to_string(),
        JOB_DIGEST_REWRITE.to_string(),
        JOB_REINDEX.to_string(),
        JOB_RECONCILE.to_string(),
        JOB_ROLLUPS.to_string(),
        JOB_HOT.to_string(),
        JOB_TOPICS.to_string(),
        JOB_GOLDEN.to_string(),
    ];
    for subject in &concrete {
        assert_eq!(stream_of(subject).len(), 1, "{subject}");
    }
}

#[test]
fn core_subjects_are_in_no_stream() {
    for subject in [
        RPC_EMBED.to_string(),
        COLLECTOR_STATUS.to_string(),
        heartbeat("agent"),
        ctl_collector("status"),
    ] {
        assert!(stream_of(&subject).is_empty(), "{subject}");
    }
}

#[test]
fn subject_builders_make_the_documented_names() {
    assert_eq!(msg_ingested(-1001), "msg.ingested.-1001");
    assert_eq!(enrich_done("ocr"), "enrich.done.ocr");
    assert_eq!(alert("critical"), "evt.alert.critical");
    assert_eq!(ctl_collector("pause"), "ctl.collector.pause");
    assert_eq!(heartbeat("indexer"), "evt.heartbeat.indexer");
}

#[test]
fn the_delivery_policy_matches_the_backoff_table() {
    assert_eq!(MAX_DELIVER as usize, BACKOFF.len() + 1);
    assert!(BACKOFF.windows(2).all(|pair| pair[0] < pair[1]));
}

#[test]
fn retention_is_counted_in_days() {
    assert_eq!(retention_days(&STREAM_MSG), 14);
    assert_eq!(retention_days(&STREAM_MEDIA), 30);
    assert_eq!(retention_days(&STREAM_DIGEST), 90);
    assert_eq!(retention_days(&STREAM_JOBS), 7);
}

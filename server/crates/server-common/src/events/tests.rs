use std::collections::BTreeSet;
use std::path::PathBuf;

use pretty_assertions::assert_eq;
use serde::Serialize;
use serde_json::{Value, json};

use super::*;

fn ts(text: &str) -> Timestamp {
    text.parse().unwrap()
}

fn schema() -> Value {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../contracts/events/payloads.schema.json");
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

fn schema_keys(definition: &str) -> BTreeSet<String> {
    schema()["$defs"][definition]["properties"]
        .as_object()
        .unwrap_or_else(|| panic!("no definition {definition}"))
        .keys()
        .cloned()
        .collect()
}

fn keys_of<T: Serialize>(payload: &T) -> BTreeSet<String> {
    serde_json::to_value(payload)
        .unwrap()
        .as_object()
        .unwrap()
        .keys()
        .cloned()
        .collect()
}

#[test]
fn an_envelope_round_trips_with_the_documented_field_names() {
    let envelope = Envelope::new("msg.ingested", "indexer", json!({ "a": 1 }));
    let value: Value = serde_json::from_slice(&envelope.encode().unwrap()).unwrap();
    let names: BTreeSet<&str> = value
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    assert_eq!(
        names,
        BTreeSet::from(["v", "id", "type", "ts", "source", "payload"])
    );
    assert_eq!(value["v"], 1);
    assert_eq!(value["type"], "msg.ingested");
    let back: Envelope<Value> = Envelope::decode(&envelope.encode().unwrap()).unwrap();
    assert_eq!(back.id, envelope.id);
    assert_eq!(back.payload, json!({ "a": 1 }));
}

#[test]
fn the_envelope_id_is_a_ulid_and_a_derived_id_is_kept() {
    let fresh = Envelope::new("t", "s", json!({}));
    assert_eq!(fresh.id.len(), 26);
    let derived = Envelope::with_id("msg:1:2:3", "t", "s", json!({}));
    assert_eq!(derived.id, "msg:1:2:3");
    assert_eq!(derived.v, ENVELOPE_VERSION);
}

#[test]
fn a_payload_that_does_not_parse_is_an_error() {
    assert!(Envelope::<MsgDeleted>::decode(b"{\"v\":1}").is_err());
}

#[test]
fn a_short_text_is_not_clipped() {
    assert_eq!(clip_text("hello"), ("hello".to_string(), false));
}

#[test]
fn a_long_text_is_clipped_on_a_character_boundary() {
    let text = "ё".repeat(MAX_EVENT_TEXT_BYTES);
    let (clipped, was_clipped) = clip_text(&text);
    assert!(was_clipped);
    assert!(clipped.len() <= MAX_EVENT_TEXT_BYTES);
    assert!(clipped.chars().all(|c| c == 'ё'));
    assert_eq!(clipped.len(), MAX_EVENT_TEXT_BYTES);
    let odd = format!("a{}", "ё".repeat(MAX_EVENT_TEXT_BYTES));
    let (clipped, _) = clip_text(&odd);
    assert_eq!(clipped.len(), MAX_EVENT_TEXT_BYTES - 1);
}

#[test]
fn the_message_payloads_use_the_contract_names() {
    let ingested = MsgIngested {
        chat_id: 1,
        msg_id: 2,
        date: ts("2026-12-20T10:00:00Z"),
        text: Some("x".to_string()),
        text_truncated: false,
        lang: Some("ru".to_string()),
        text_hash: Some(5),
        sender_id: Some(6),
        reply_to: Some(7),
        topic_id: Some(8),
        grouped_id: Some(9),
        forwarded: false,
        service: Some("pin".to_string()),
        media_type: Some(MediaType::VideoNote),
        url_count: 1,
    };
    assert_eq!(keys_of(&ingested), schema_keys("msg.ingested"));
    assert_eq!(
        serde_json::to_value(&ingested).unwrap()["media_type"],
        "video_note"
    );

    let edited = MsgEdited {
        chat_id: 1,
        msg_id: 2,
        date: ts("2026-12-20T10:00:00Z"),
        edit_date: ts("2026-12-20T11:00:00Z"),
        text: None,
        text_truncated: false,
        lang: None,
        text_hash: None,
    };
    assert_eq!(keys_of(&edited), schema_keys("msg.edited"));

    let deleted = MsgDeleted {
        chat_id: 1,
        msg_ids: vec![1, 2],
        deleted_at: ts("2026-12-20T10:00:00Z"),
    };
    assert_eq!(keys_of(&deleted), schema_keys("msg.deleted"));
}

#[test]
fn the_job_and_service_payloads_use_the_contract_names() {
    let build = DigestBuildJob {
        period_from: ts("2026-12-13T00:00:00Z"),
        period_to: ts("2026-12-20T00:00:00Z"),
        target: "@c".to_string(),
        chat_tags: vec![],
        chat_ids: vec![],
        style: None,
        requested_by: "cli".to_string(),
        schedule: None,
    };
    assert_eq!(keys_of(&build), schema_keys("job.digest.build"));
    let rewrite = DigestRewriteJob {
        digest_id: 1,
        item_no: None,
        instructions: None,
        requested_by: "cli".to_string(),
    };
    assert_eq!(keys_of(&rewrite), schema_keys("job.digest.rewrite"));
    let reindex = ReindexJob {
        chat_id: None,
        from: None,
        requested_by: "cli".to_string(),
    };
    assert_eq!(keys_of(&reindex), schema_keys("job.reindex"));
    let period = PeriodJob {
        from: None,
        to: None,
        requested_by: "cli".to_string(),
    };
    assert_eq!(keys_of(&period), schema_keys("job.period"));
    let heartbeat = Heartbeat {
        service: "agent".to_string(),
        at: ts("2026-12-20T10:00:00Z"),
        version: "1".to_string(),
    };
    assert_eq!(keys_of(&heartbeat), schema_keys("heartbeat"));
    let link = LinkFound {
        url: "https://a.example".to_string(),
        url_hash: "h".to_string(),
        chat_id: 1,
        msg_id: 2,
        date: ts("2026-12-20T10:00:00Z"),
    };
    assert_eq!(keys_of(&link), schema_keys("link.found"));
    let digest = DigestEvent {
        digest_id: 1,
        status: DigestStatus::Draft,
        target: "@c".to_string(),
        period_from: ts("2026-12-13T00:00:00Z"),
        period_to: ts("2026-12-20T00:00:00Z"),
        publish_at: None,
    };
    assert_eq!(keys_of(&digest), schema_keys("digest.event"));
    let alert = Alert {
        level: AlertLevel::Warning,
        code: "c".to_string(),
        service: "s".to_string(),
        message: "m".to_string(),
        details: json!({}),
    };
    assert_eq!(keys_of(&alert), schema_keys("alert"));
}

#[test]
fn the_embedding_request_and_reply_use_the_contract_names() {
    let request = EmbedRequest {
        texts: vec!["a".to_string()],
        kind: EmbedKind::Query,
    };
    assert_eq!(keys_of(&request), schema_keys("rpc.embed.request"));
    assert_eq!(serde_json::to_value(&request).unwrap()["kind"], "query");
    let reply = EmbedReply {
        model: "m".to_string(),
        dim: 1,
        vectors: vec![vec![0.5]],
        error: None,
    };
    assert_eq!(keys_of(&reply), schema_keys("rpc.embed.reply"));
    let default: EmbedRequest = serde_json::from_value(json!({ "texts": [] })).unwrap();
    assert_eq!(default.kind, EmbedKind::Query);
}

#[test]
fn the_media_job_uses_the_contract_names() {
    let job = MediaJob {
        chat_id: 1,
        msg_id: 2,
        date: ts("2026-12-20T10:00:00Z"),
        media_type: MediaType::Voice,
        file_path: "a/b".to_string(),
        sha256: "0".repeat(64),
        mime: None,
        size: None,
        duration_s: None,
        grouped_id: None,
        lang_hint: None,
        candidate: false,
    };
    assert_eq!(keys_of(&job), schema_keys("media.job"));
}

#[test]
fn a_media_type_has_a_name_a_parse_and_maybe_a_job_subject() {
    for (kind, name, subject) in [
        (MediaType::Voice, "voice", Some("media.voice")),
        (MediaType::VideoNote, "video_note", Some("media.video_note")),
        (MediaType::Audio, "audio", Some("media.audio")),
        (MediaType::Photo, "photo", Some("media.photo")),
        (MediaType::Document, "document", Some("media.document")),
        (MediaType::Video, "video", None),
        (MediaType::Sticker, "sticker", None),
        (MediaType::Other, "other", None),
    ] {
        assert_eq!(kind.as_str(), name);
        assert_eq!(MediaType::parse(name), kind);
        assert_eq!(kind.job_subject(), subject);
    }
    assert_eq!(MediaType::parse("gif"), MediaType::Other);
}

#[test]
fn an_enrichment_result_is_tagged_by_kind_and_has_its_subject() {
    let media = MediaRef {
        chat_id: 1,
        msg_id: 2,
        date: ts("2026-12-20T10:00:00Z"),
        sha256: "0".repeat(64),
        media_type: MediaType::Voice,
    };
    let done = EnrichDone::Transcript {
        media,
        model: "m".to_string(),
        lang: None,
        chars: 3,
    };
    let value = serde_json::to_value(&done).unwrap();
    assert_eq!(value["kind"], "transcript");
    assert_eq!(done.subject(), "enrich.done.transcript");
    let back: EnrichDone = serde_json::from_value(value).unwrap();
    assert!(matches!(back, EnrichDone::Transcript { chars: 3, .. }));

    let failed = EnrichDone::Failed {
        stage: "ocr".to_string(),
        media: None,
        url_hash: None,
        error: "e".to_string(),
    };
    assert_eq!(serde_json::to_value(&failed).unwrap()["kind"], "failed");
    assert_eq!(failed.subject(), "enrich.done.failed");
    let embedding = EnrichDone::Embedding {
        chat_id: 1,
        msg_id: 2,
        target: EmbeddingTarget::Text,
        model: "m".to_string(),
    };
    assert_eq!(embedding.subject(), "enrich.done.embedding");
    assert_eq!(serde_json::to_value(&embedding).unwrap()["target"], "text");
}

#[test]
fn statuses_and_levels_have_stable_names() {
    for (status, name) in [
        (DigestStatus::Building, "building"),
        (DigestStatus::Draft, "draft"),
        (DigestStatus::Approved, "approved"),
        (DigestStatus::Published, "published"),
        (DigestStatus::Rejected, "rejected"),
        (DigestStatus::Failed, "failed"),
    ] {
        assert_eq!(status.as_str(), name);
        assert_eq!(serde_json::to_value(status).unwrap(), name);
    }
    for (level, name) in [
        (AlertLevel::Info, "info"),
        (AlertLevel::Warning, "warning"),
        (AlertLevel::Critical, "critical"),
    ] {
        assert_eq!(level.as_str(), name);
        assert_eq!(serde_json::to_value(level).unwrap(), name);
    }
}

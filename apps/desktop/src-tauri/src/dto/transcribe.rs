//! The Transcription module's event payloads (Q68).

use serde::Serialize;

/// A `transcribe:event`: everything a run reports, in order, with the run it belongs to.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TranscribeEventPayload {
    pub run_id: String,
    #[serde(flatten)]
    pub event: homedeck_transcribe::TranscribeEvent,
}

/// A `transcribe:resources` reading, about once a second while a run works.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TranscribeResourcesEvent {
    pub run_id: String,
    pub sample: homedeck_transcribe::ResourceSample,
}

/// A `transcribe:finished` event, exactly one per run. `result` is present exactly when
/// `ok`; a cancelled run is `ok` with `cancelled` set and the jobs that finished.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TranscribeFinishedEvent {
    pub run_id: String,
    pub ok: bool,
    pub cancelled: bool,
    pub error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error_code: Option<&'static str>,
    pub result: Option<homedeck_transcribe::TranscribeReport>,
}

/// A `transcribe:compare` event.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TranscribeCompareEventPayload {
    pub run_id: String,
    #[serde(flatten)]
    pub event: homedeck_transcribe::CompareEvent,
}

/// A `transcribe:compare-finished` event, exactly one per comparison.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TranscribeCompareFinishedEvent {
    pub run_id: String,
    pub ok: bool,
    pub error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error_code: Option<&'static str>,
    pub result: Option<homedeck_transcribe::CompareReport>,
}

/// A `transcribe:update` event: one item's phase and bytes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TranscribeUpdateEventPayload {
    pub run_id: String,
    #[serde(flatten)]
    pub event: homedeck_transcribe_updates::ApplyEvent,
}

/// A `transcribe:update-finished` event, exactly one per update run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TranscribeUpdateFinishedEvent {
    pub run_id: String,
    pub ok: bool,
    pub error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error_code: Option<&'static str>,
    pub result: Option<homedeck_transcribe_updates::ApplyReport>,
}

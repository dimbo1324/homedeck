//! Identifiers: event ids are ULIDs; deterministic ids name facts that may be emitted twice.

/// A fresh ULID, sortable by creation time.
pub fn new_event_id() -> String {
    ulid::Ulid::new().to_string()
}

/// A stable event id for "this fact about this message", so that the same fact emitted again
/// (a reindex, a re-read part) is dropped by JetStream's duplicate window and recognised by
/// a consumer's dedup table. `version` distinguishes facts that legitimately repeat, such as
/// successive edits (the edit's timestamp).
pub fn message_event_id(kind: &str, chat_id: i64, msg_id: i64, version: i64) -> String {
    format!("{kind}:{chat_id}:{msg_id}:{version}")
}

/// A stable id for a job on a file: one transcription per file content and model.
pub fn blob_event_id(kind: &str, sha256: &str) -> String {
    format!("{kind}:{sha256}")
}

use axum::http::StatusCode;
use pretty_assertions::assert_eq;

use super::manifest::{Kind, Manifest, Piece, PieceKind, VolumeEntry};
use super::{BackupError, empty_logs, log_result};
use crate::backup::logs::LogOutcome;
use crate::failure::ApiFailure;

#[test]
fn each_failure_has_the_status_the_caller_can_act_on() {
    let status = |error: BackupError| ApiFailure::from(error).status();
    assert_eq!(status(BackupError::Busy), StatusCode::CONFLICT);
    assert_eq!(status(BackupError::NotFound), StatusCode::NOT_FOUND);
    assert_eq!(status(BackupError::BadId), StatusCode::BAD_REQUEST);
    assert_eq!(
        status(BackupError::NoSpace {
            needed: 10,
            free: 1
        }),
        StatusCode::INSUFFICIENT_STORAGE
    );
    assert_eq!(
        status(BackupError::Dump("x".into())),
        StatusCode::INTERNAL_SERVER_ERROR
    );
    assert_eq!(
        status(BackupError::Cancelled),
        StatusCode::INTERNAL_SERVER_ERROR
    );
}

#[test]
fn a_full_disk_says_how_much_was_needed_and_how_much_there_is() {
    let message = BackupError::NoSpace {
        needed: 5_000,
        free: 100,
    }
    .to_string();
    assert!(
        message.contains("5000") && message.contains("100"),
        "{message}"
    );
}

#[test]
fn a_skipped_log_archive_carries_its_reason_and_no_files() {
    let result = log_result(LogOutcome::Skipped("no Docker proxy is configured".into()));
    assert_eq!(result.outcome, "skipped");
    assert_eq!(
        result.reason.as_deref(),
        Some("no Docker proxy is configured")
    );
    assert_eq!((result.files, result.lines, result.volumes), (0, 0, 0));
}

#[test]
fn an_archived_log_set_is_summed_from_its_manifest() {
    let at = jiff::Timestamp::from_second(1_800_000_000).expect("an instant");
    let piece = |name: &str, lines: u64| Piece {
        rows: Some(lines),
        ..Piece::new(name, PieceKind::Log)
    };
    let manifest = Manifest {
        format: 1,
        kind: Kind::Logs,
        id: "2026-12-21T03-00-00Z".into(),
        server_version: "0.1.0".into(),
        postgres_version: None,
        schema_version: None,
        started_at: at,
        finished_at: at,
        max_volume_bytes: 1_000_000,
        covers_from: None,
        covers_to: Some(at),
        tables: Vec::new(),
        volumes: vec![VolumeEntry {
            number: 1,
            file: "f.zip".into(),
            bytes: 900,
            sha256: "aa".into(),
            pieces: vec![piece("a/1.jsonl", 10), piece("b/1.jsonl", 5)],
        }],
    };
    let result = log_result(LogOutcome::Archived {
        manifest: Box::new(manifest),
        folder: "/data/backups/logs/x".into(),
        kept: 4,
    });
    assert_eq!(result.outcome, "ok");
    assert_eq!(
        (result.files, result.lines, result.bytes, result.kept),
        (2, 15, 900, 4)
    );
    assert_eq!(result.folder.as_deref(), Some("/data/backups/logs/x"));
    assert_eq!(empty_logs().outcome, "skipped");
}

//! Backups of the database and of the logs (Q72 item 1): zip volumes no larger than
//! `[backup] max_volume_bytes`, each opening on its own, with a manifest beside them.
//! `docs/backups.md` describes the layout and how to restore from the zips alone.

use std::time::Instant;

use server_common::api::{
    BackupList, BackupResult, BackupSummary, BackupVolumeView, LogArchiveResult,
};
use server_common::logging::observe;
use server_common::process;

use self::logs::LogOutcome;
use self::manifest::{Kind, Manifest};
use crate::state::AppState;
use crate::storage::roots;

pub(crate) mod check;
pub(crate) mod database;
mod error;
pub(crate) mod logs;
pub(crate) mod manifest;
mod pack;
mod pgtools;
mod retention;
mod snapshot;

pub(crate) use error::BackupError;
pub(crate) use pgtools::PgTools;

/// The database backup, then the log archive; a failed archive does not undo the backup.
pub(crate) async fn run(state: &AppState) -> Result<BackupResult, BackupError> {
    observe(process!("control.backup"), dump(state)).await
}

async fn dump(state: &AppState) -> Result<BackupResult, BackupError> {
    let _running = state
        .backup_lock
        .try_lock()
        .map_err(|_| BackupError::Busy)?;
    let started = Instant::now();
    let finished = database::run(state).await?;
    let readable = roots::backup_read_roots(state, Kind::Postgres.directory()).await?;
    let kept = retention::prune_across(&readable, state.config.backups_kept()).await?;
    let logs = match logs::archive(state).await {
        Ok(outcome) => log_result(outcome),
        Err(error) => {
            tracing::warn!(%error, "the log archive failed");
            LogArchiveResult {
                outcome: "failed".to_string(),
                reason: Some(error.to_string()),
                ..empty_logs()
            }
        }
    };
    let manifest = finished.manifest;
    Ok(BackupResult {
        id: manifest.id.clone(),
        folder: finished.folder.display().to_string(),
        volumes: volume_views(&manifest),
        pieces: manifest.piece_count(),
        rows: manifest.tables.iter().map(|table| table.rows).sum(),
        bytes: manifest.bytes(),
        took_s: started.elapsed().as_secs_f64(),
        kept,
        logs,
    })
}

fn volume_views(manifest: &Manifest) -> Vec<BackupVolumeView> {
    manifest
        .volumes
        .iter()
        .map(|volume| BackupVolumeView {
            number: volume.number,
            file: volume.file.clone(),
            bytes: volume.bytes,
            sha256: volume.sha256.clone(),
        })
        .collect()
}

fn empty_logs() -> LogArchiveResult {
    LogArchiveResult {
        outcome: "skipped".to_string(),
        id: None,
        folder: None,
        volumes: 0,
        files: 0,
        lines: 0,
        bytes: 0,
        kept: 0,
        reason: None,
    }
}

fn log_result(outcome: LogOutcome) -> LogArchiveResult {
    match outcome {
        LogOutcome::Skipped(reason) => LogArchiveResult {
            reason: Some(reason),
            ..empty_logs()
        },
        LogOutcome::Archived {
            manifest,
            folder,
            kept,
        } => LogArchiveResult {
            outcome: "ok".to_string(),
            id: Some(manifest.id.clone()),
            folder: Some(folder.display().to_string()),
            volumes: manifest.volumes.len(),
            files: manifest.piece_count(),
            lines: manifest.pieces().filter_map(|piece| piece.rows).sum(),
            bytes: manifest.bytes(),
            kept,
            reason: None,
        },
    }
}

pub(crate) async fn list(state: &AppState) -> Result<BackupList, BackupError> {
    Ok(BackupList {
        postgres: summaries(state, Kind::Postgres).await?,
        logs: summaries(state, Kind::Logs).await?,
    })
}

async fn summaries(state: &AppState, kind: Kind) -> Result<Vec<BackupSummary>, BackupError> {
    let mut summaries = Vec::new();
    for (_, root) in roots::backup_read_roots(state, kind.directory()).await? {
        for id in retention::finished(&root).await? {
            match retention::read_manifest(&root, &id).await {
                Ok(manifest) => summaries.push(BackupSummary {
                    id,
                    started_at: manifest.started_at,
                    finished_at: manifest.finished_at,
                    volumes: manifest.volumes.len(),
                    bytes: manifest.bytes(),
                    server_version: manifest.server_version,
                }),
                Err(error) => {
                    tracing::warn!(%error, backup = %id, "a backup folder has no readable manifest")
                }
            }
        }
    }
    summaries.sort_by(|a, b| b.id.cmp(&a.id));
    Ok(summaries)
}

#[cfg(test)]
mod tests;

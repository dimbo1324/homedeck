//! The nightly Postgres backup: `pg_dump -Fc` into `backups/postgres/YYYY-MM-DD.dump`, the
//! newest fourteen kept.

use std::process::Stdio;
use std::time::Instant;

use jiff::Timestamp;
use server_common::api::BackupResult;
use server_common::logging::{note, observe};
use server_common::process;
use tokio::process::Command;

use crate::failure::ApiFailure;
use crate::input::clip;
use crate::state::AppState;

const KEEP: usize = 14;
const STDERR_CHARS: usize = 500;

#[derive(Debug, thiserror::Error)]
pub(crate) enum BackupError {
    #[error("a backup is already running")]
    Busy,
    #[error("backup files: {0}")]
    Io(#[from] std::io::Error),
    #[error("pg_dump failed: {0}")]
    Dump(String),
}

impl From<BackupError> for ApiFailure {
    fn from(error: BackupError) -> Self {
        match error {
            BackupError::Busy => ApiFailure::conflict("a backup is already running"),
            other => ApiFailure::internal(other),
        }
    }
}

pub(crate) async fn run(state: &AppState) -> Result<BackupResult, BackupError> {
    observe(process!("control.backup"), dump(state)).await
}

async fn dump(state: &AppState) -> Result<BackupResult, BackupError> {
    let _running = state
        .backup_lock
        .try_lock()
        .map_err(|_| BackupError::Busy)?;
    let started = Instant::now();
    let directory = state.env.paths.backups.join("postgres");
    tokio::fs::create_dir_all(&directory).await?;

    let date = Timestamp::now()
        .to_zoned(state.zone.clone())
        .strftime("%Y-%m-%d")
        .to_string();
    let target = directory.join(format!("{date}.dump"));
    let partial = directory.join(format!("{date}.dump.partial"));
    let postgres = &state.postgres;

    let output = Command::new("pg_dump")
        .arg("--format=custom")
        .arg("--no-password")
        .args(["--host", &postgres.host])
        .args(["--port", &postgres.port.to_string()])
        .args(["--username", &postgres.user])
        .args(["--dbname", &postgres.database])
        .arg("--file")
        .arg(&partial)
        .env("PGPASSWORD", postgres.password.expose())
        .stdin(Stdio::null())
        .kill_on_drop(true)
        .output()
        .await?;
    if !output.status.success() {
        let _ = tokio::fs::remove_file(&partial).await;
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(BackupError::Dump(clip(stderr.trim(), STDERR_CHARS)));
    }
    tokio::fs::rename(&partial, &target).await?;
    let bytes = tokio::fs::metadata(&target).await?.len();
    let kept = prune(&directory).await?;
    note("bytes", bytes);
    note("kept", kept);
    Ok(BackupResult {
        file: target.display().to_string(),
        bytes,
        took_s: started.elapsed().as_secs_f64(),
        kept,
    })
}

/// Deletes all but the newest [`KEEP`] dumps (the date in the name orders them) and returns
/// how many remain.
async fn prune(directory: &std::path::Path) -> Result<usize, BackupError> {
    let mut names = Vec::new();
    let mut entries = tokio::fs::read_dir(directory).await?;
    while let Some(entry) = entries.next_entry().await? {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.ends_with(".dump") && entry.file_type().await?.is_file() {
            names.push(name);
        }
    }
    names.sort_unstable_by(|a, b| b.cmp(a));
    for stale in names.iter().skip(KEEP) {
        if let Err(error) = tokio::fs::remove_file(directory.join(stale)).await {
            tracing::warn!(%error, file = %stale, "could not delete an old backup");
        }
    }
    Ok(names.len().min(KEEP))
}

#[cfg(test)]
mod tests;

//! The restore check: every SHA-256, then every piece loaded into a new database on the
//! same server, then the row counts compared with the manifest, and the database dropped.
//! The answer is a list of what is wrong, not a bare yes or no; the owner is told either way.

use std::time::Instant;

use jiff::Timestamp;
use server_common::api::BackupCheckResult;
use server_common::events::AlertLevel;
use server_common::logging::{note, observe};
use server_common::process;

use self::throwaway::{PREFIX, Throwaway};
use super::error::BackupError;
use super::manifest::{Kind, Manifest, PieceKind};
use super::retention;
use crate::state::AppState;
use crate::storage::roots;

pub(crate) mod throwaway;
mod verify;

pub(crate) async fn run(
    state: &AppState,
    id: Option<String>,
) -> Result<BackupCheckResult, BackupError> {
    let _running = state.check_lock.try_lock().map_err(|_| BackupError::Busy)?;
    let readable = roots::backup_read_roots(state, Kind::Postgres.directory()).await?;
    let id = match id {
        Some(id) if retention::is_stamp(&id) => id,
        Some(_) => return Err(BackupError::BadId),
        None => {
            let mut newest = Vec::new();
            for (_, root) in &readable {
                newest.extend(retention::finished(root).await?);
            }
            newest.sort_unstable_by(|a, b| b.cmp(a));
            newest.into_iter().next().ok_or(BackupError::NotFound)?
        }
    };
    let span = process!("control.backup_check", backup = %id);
    let outcome = observe(span, check(state, &id)).await;
    announce(state, &id, &outcome).await;
    outcome
}

async fn check(state: &AppState, id: &str) -> Result<BackupCheckResult, BackupError> {
    let started = Instant::now();
    let readable = roots::backup_read_roots(state, Kind::Postgres.directory()).await?;
    let root = roots::holder(&readable, id)
        .ok_or(BackupError::NotFound)?
        .to_path_buf();
    let manifest = retention::read_manifest(&root, id).await?;
    let folder = root.join(id);
    let mut result = BackupCheckResult {
        id: id.to_string(),
        ok: false,
        volumes: manifest.volumes.len(),
        pieces: manifest.piece_count(),
        tables: manifest.tables.len(),
        rows: 0,
        took_s: 0.0,
        failures: Vec::new(),
    };

    let verified = {
        let (folder, manifest, cancel) = (folder.clone(), manifest.clone(), state.cancel.clone());
        tokio::task::spawn_blocking(move || verify::volumes(&folder, &manifest, &cancel)).await??
    };
    result.failures = verified;
    if result.failures.is_empty() {
        restore_and_compare(state, &folder, &manifest, &mut result).await?;
    }
    result.ok = result.failures.is_empty();
    result.took_s = started.elapsed().as_secs_f64();
    note("ok", result.ok);
    note("volumes", result.volumes);
    note("pieces", result.pieces);
    note("tables", result.tables);
    note("rows", result.rows);
    note("failures", result.failures.len());
    Ok(result)
}

pub(crate) async fn restore_and_compare(
    state: &AppState,
    folder: &std::path::Path,
    manifest: &Manifest,
    result: &mut BackupCheckResult,
) -> Result<(), BackupError> {
    throwaway::sweep(&state.pool).await?;
    let name = format!("{PREFIX}{}", Timestamp::now().as_nanosecond());
    let scratch = Throwaway::create(&state.pool, name).await?;
    let beside = folder.parent().unwrap_or(&state.env.paths.backups);
    let work = beside.join(format!(".check-{}", Timestamp::now().as_nanosecond()));
    tokio::fs::create_dir_all(&work).await?;
    let loaded = load_all(state, folder, manifest, &scratch, &work, result).await;
    if let Err(error) = tokio::fs::remove_dir_all(&work).await {
        tracing::warn!(%error, "could not remove the check's temporary folder");
    }
    let dropped = scratch.drop_now().await;
    loaded?;
    dropped
}

pub(crate) async fn load_all(
    state: &AppState,
    folder: &std::path::Path,
    manifest: &Manifest,
    scratch: &Throwaway,
    work: &std::path::Path,
    result: &mut BackupCheckResult,
) -> Result<(), BackupError> {
    let mut connection = scratch.connect(&state.postgres).await?;
    for volume in &manifest.volumes {
        for piece in &volume.pieces {
            let path = work.join("piece");
            let (volume_path, name, cancel) = (
                folder.join(&volume.file),
                piece.name.clone(),
                state.cancel.clone(),
            );
            let target = path.clone();
            let (sha256, _) = tokio::task::spawn_blocking(move || {
                verify::extract(&volume_path, &name, &target, &cancel)
            })
            .await??;
            if sha256 != piece.sha256 {
                result.failures.push(format!(
                    "piece {}: its SHA-256 differs from the manifest",
                    piece.name
                ));
                return Ok(());
            }
            let loaded = match piece.kind {
                PieceKind::PgDump => {
                    state
                        .pg_tools
                        .restore(&state.postgres, scratch.name(), &path, &state.cancel)
                        .await
                }
                PieceKind::Copy => {
                    let statement = piece.load.as_deref().unwrap_or_default();
                    throwaway::load_copy(&mut connection, statement, &path)
                        .await
                        .map(|_| ())
                }
                PieceKind::Log => Ok(()),
            };
            let _ = tokio::fs::remove_file(&path).await;
            if let Err(error) = loaded {
                if matches!(error, BackupError::Cancelled) {
                    return Err(error);
                }
                tracing::warn!(piece = %piece.name, "a piece did not restore");
                result.failures.push(format!(
                    "piece {} could not be restored; run its restore command by hand to see why",
                    piece.name
                ));
                return Ok(());
            }
        }
    }
    for expected in &manifest.tables {
        match throwaway::count(&mut connection, &expected.table).await {
            Ok(rows) if rows == expected.rows => result.rows += rows,
            Ok(rows) => result.failures.push(format!(
                "table {}: restored {rows} rows, the manifest says {}",
                expected.table, expected.rows
            )),
            Err(_) => result.failures.push(format!(
                "table {} is missing after the restore",
                expected.table
            )),
        }
    }
    Ok(())
}

async fn announce(state: &AppState, id: &str, outcome: &Result<BackupCheckResult, BackupError>) {
    let (level, code, message, details) = match outcome {
        Ok(result) if result.ok => (
            AlertLevel::Info,
            "backup_check_ok",
            format!(
                "Проверка восстановления бэкапа {id} прошла: {} томов, {} таблиц, {} строк.",
                result.volumes, result.tables, result.rows
            ),
            serde_json::json!({ "backup": id, "volumes": result.volumes, "tables": result.tables, "rows": result.rows }),
        ),
        Ok(result) => (
            AlertLevel::Warning,
            "backup_check_failed",
            format!(
                "Бэкап {id} не прошёл проверку восстановления: {}",
                result.failures.join("; ")
            ),
            serde_json::json!({ "backup": id, "failures": result.failures }),
        ),
        Err(error) => (
            AlertLevel::Warning,
            "backup_check_failed",
            format!("Не удалось проверить восстановление бэкапа {id}: {error}"),
            serde_json::json!({ "backup": id, "error": error.to_string() }),
        ),
    };
    if let Err(error) = state.bus.alert(level, code, message, details).await {
        tracing::warn!(%error, "could not raise the backup check alert");
    }
}

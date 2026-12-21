//! Looking at a backup without touching a database: the files, their sizes and hashes, and
//! whether each volume says what the manifest says about it.

use std::collections::BTreeMap;
use std::fs::File;
use std::io::{Read, Write};
use std::path::Path;

use sha2::{Digest, Sha256};
use tokio_util::sync::CancellationToken;

use crate::backup::error::BackupError;
use crate::backup::manifest::{Manifest, VOLUME_FILE, VolumeEntry, VolumeJson};
use crate::backup::pack::hash_file;

/// What is wrong with the set of volumes, one line each. Empty: the set is whole.
pub(crate) fn volumes(
    folder: &Path,
    manifest: &Manifest,
    cancel: &CancellationToken,
) -> Result<Vec<String>, BackupError> {
    let mut failures = Vec::new();
    for (index, volume) in manifest.volumes.iter().enumerate() {
        if usize::try_from(volume.number).ok() != Some(index + 1) {
            failures.push(format!(
                "volume {} is listed in position {}",
                volume.number,
                index + 1
            ));
        }
        failures.extend(volume_problems(folder, manifest, volume, cancel)?);
    }
    failures.extend(piece_totals(manifest));
    Ok(failures)
}

fn volume_problems(
    folder: &Path,
    manifest: &Manifest,
    volume: &VolumeEntry,
    cancel: &CancellationToken,
) -> Result<Vec<String>, BackupError> {
    let label = format!("volume {} ({})", volume.number, volume.file);
    let path = folder.join(&volume.file);
    let Ok(meta) = std::fs::metadata(&path) else {
        return Ok(vec![format!("{label} is missing")]);
    };
    if meta.len() != volume.bytes {
        return Ok(vec![format!(
            "{label} is {} bytes, the manifest says {}",
            meta.len(),
            volume.bytes
        )]);
    }
    if hash_file(&path, cancel)? != volume.sha256 {
        return Ok(vec![format!(
            "{label}: its SHA-256 differs from the manifest"
        )]);
    }
    let described = match read_volume_json(&path) {
        Ok(described) => described,
        Err(_) => {
            return Ok(vec![format!(
                "{label} does not open as a zip with a {VOLUME_FILE}"
            )]);
        }
    };
    let expected = VolumeJson {
        backup_id: manifest.id.clone(),
        volume: volume.number,
        kind: manifest.kind,
        pieces: volume.pieces.clone(),
    };
    if described != expected {
        return Ok(vec![format!(
            "{label}: its {VOLUME_FILE} differs from the manifest"
        )]);
    }
    Ok(Vec::new())
}

fn read_volume_json(path: &Path) -> Result<VolumeJson, BackupError> {
    let mut archive = zip::ZipArchive::new(File::open(path)?)?;
    let mut entry = archive.by_name(VOLUME_FILE)?;
    let mut text = Vec::new();
    entry.read_to_end(&mut text)?;
    serde_json::from_slice(&text).map_err(|error| BackupError::Io(std::io::Error::other(error)))
}

/// The pieces of a table must add up to the rows the manifest lists for it.
fn piece_totals(manifest: &Manifest) -> Vec<String> {
    let by_piece = manifest.piece_rows_by_table();
    let mut failures = Vec::new();
    let listed: BTreeMap<&str, u64> = manifest
        .tables
        .iter()
        .map(|entry| (entry.table.as_str(), entry.rows))
        .collect();
    for (table, rows) in &listed {
        let in_pieces = by_piece.get(*table).copied().unwrap_or(0);
        if in_pieces != *rows {
            failures.push(format!(
                "table {table}: its pieces hold {in_pieces} rows, the manifest lists {rows}"
            ));
        }
    }
    for table in by_piece.keys() {
        if !listed.contains_key(table.as_str()) {
            failures.push(format!(
                "table {table} has pieces but is not in the manifest"
            ));
        }
    }
    failures
}

/// Writes one piece of a volume to `destination`; returns its SHA-256 and size.
pub(crate) fn extract(
    volume: &Path,
    name: &str,
    destination: &Path,
    cancel: &CancellationToken,
) -> Result<(String, u64), BackupError> {
    let mut archive = zip::ZipArchive::new(File::open(volume)?)?;
    let mut entry = archive.by_name(name)?;
    let mut output = File::create(destination)?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; 256 * 1024];
    let mut size = 0u64;
    loop {
        if cancel.is_cancelled() {
            return Err(BackupError::Cancelled);
        }
        let read = entry.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
        output.write_all(&buffer[..read])?;
        size += read as u64;
    }
    output.sync_all()?;
    Ok((format!("{:x}", hasher.finalize()), size))
}

#[cfg(test)]
mod tests;

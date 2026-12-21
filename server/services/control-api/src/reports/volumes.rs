//! The volumes behind the data folders as the control API sees them: folders on one device are
//! one volume, so the same disk is never reported (or warned about) twice.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use server_common::api::VolumeFigure;
use server_common::env::DataPaths;
use server_common::storage::Storage;

use crate::diskinfo;
use crate::storage::roots;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Reading {
    pub(crate) role: &'static str,
    pub(crate) device: u64,
    pub(crate) total_bytes: u64,
    pub(crate) free_bytes: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Volume {
    /// The folders' roles joined by `+`, sorted: `archive+backups`. Stable while the mounts are.
    pub(crate) key: String,
    pub(crate) roles: Vec<&'static str>,
    pub(crate) total_bytes: u64,
    pub(crate) free_bytes: u64,
}

impl Volume {
    /// 100 for a volume that reports no size, so it never looks full.
    pub(crate) fn free_percent(&self) -> f64 {
        if self.total_bytes == 0 {
            return 100.0;
        }
        self.free_bytes as f64 * 100.0 / self.total_bytes as f64
    }

    pub(crate) fn holds(&self, role: &str) -> bool {
        self.roles.contains(&role)
    }

    pub(crate) fn figure(&self) -> VolumeFigure {
        VolumeFigure {
            volume: self.key.clone(),
            roles: self.roles.iter().map(|role| (*role).to_string()).collect(),
            total_bytes: self.total_bytes,
            free_bytes: self.free_bytes,
            free_percent: self.free_percent(),
        }
    }
}

pub(crate) fn folders(paths: &DataPaths) -> Vec<(&'static str, PathBuf)> {
    vec![
        ("archive", paths.archive.clone()),
        ("backups", paths.backups.clone()),
        ("config", paths.config.clone()),
        ("exports", paths.exports.clone()),
        ("models", paths.models.clone()),
        ("session", paths.session.clone()),
    ]
}

/// A role name for a sealed part's disk: `part2`, `part3`, … (the roles are fixed words, so
/// numbers beyond the table share `parts`).
fn part_role(number: u32) -> &'static str {
    const ROLES: [&str; 16] = [
        "part1", "part2", "part3", "part4", "part5", "part6", "part7", "part8", "part9", "part10",
        "part11", "part12", "part13", "part14", "part15", "part16",
    ];
    usize::try_from(number)
        .ok()
        .and_then(|number| number.checked_sub(1))
        .and_then(|index| ROLES.get(index))
        .copied()
        .unwrap_or("parts")
}

/// The folders to look at with the registry in hand: the data folders as written now (the
/// active part's archive, backups and exports), and the disk of every other online part, so
/// that a disk that is only read from is not forgotten.
pub(crate) fn folders_with_parts(
    paths: &DataPaths,
    storage: &Storage,
) -> Vec<(&'static str, PathBuf)> {
    let shown = roots::effective(paths, storage);
    let mut found = folders(&shown);
    for number in storage.online_parts() {
        let Some(dirs) = storage.dirs(number) else {
            continue;
        };
        let written_now = [&shown.archive, &shown.backups, &shown.exports]
            .iter()
            .any(|dir| **dir == dirs.archive || **dir == dirs.backups || **dir == dirs.exports);
        if !written_now {
            found.push((part_role(number), dirs.archive));
        }
    }
    found
}

/// One volume per device, in the order of the first role found on it.
pub(crate) fn group(readings: Vec<Reading>) -> Vec<Volume> {
    let mut by_device: BTreeMap<u64, Vec<Reading>> = BTreeMap::new();
    for reading in readings {
        by_device.entry(reading.device).or_default().push(reading);
    }
    let mut volumes: Vec<Volume> = by_device
        .into_values()
        .filter_map(|mut group| {
            group.sort_by_key(|reading| reading.role);
            let first = group.first()?.clone();
            let roles: Vec<&'static str> = group.iter().map(|reading| reading.role).collect();
            Some(Volume {
                key: roles.join("+"),
                roles,
                total_bytes: first.total_bytes,
                free_bytes: first.free_bytes,
            })
        })
        .collect();
    volumes.sort_by(|a, b| a.key.cmp(&b.key));
    volumes
}

#[cfg(unix)]
fn device_of(path: &Path) -> Option<u64> {
    use std::os::unix::fs::MetadataExt;
    std::fs::metadata(path).ok().map(|metadata| metadata.dev())
}

#[cfg(not(unix))]
fn device_of(_path: &Path) -> Option<u64> {
    None
}

async fn read(role: &'static str, path: PathBuf) -> Option<Reading> {
    let probe = path.clone();
    let device = tokio::task::spawn_blocking(move || device_of(&probe))
        .await
        .ok()
        .flatten()?;
    let usage = diskinfo::usage(path).await?;
    Some(Reading {
        role,
        device,
        total_bytes: usage.total_bytes,
        free_bytes: usage.free_bytes,
    })
}

/// Every volume that can be measured; a folder that is missing or on a platform without the
/// call is left out, not reported as empty.
pub(crate) async fn measure(paths: &DataPaths) -> Vec<Volume> {
    let mut readings = Vec::new();
    let wanted = {
        let paths = paths.clone();
        tokio::task::spawn_blocking(move || match roots::load(&paths) {
            Ok(storage) => folders_with_parts(&paths, &storage),
            Err(error) => {
                tracing::warn!(%error, "the storage registry cannot be read; only the data folders are measured");
                folders(&paths)
            }
        })
        .await
        .unwrap_or_default()
    };
    for (role, path) in wanted {
        if let Some(reading) = read(role, path).await {
            readings.push(reading);
        }
    }
    group(readings)
}

#[cfg(test)]
mod tests;

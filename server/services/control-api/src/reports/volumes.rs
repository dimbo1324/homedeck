//! The volumes behind the data folders as the control API sees them: folders on one device are
//! one volume, so the same disk is never reported (or warned about) twice.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use server_common::api::VolumeFigure;
use server_common::env::DataPaths;

use crate::diskinfo;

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
    for (role, path) in folders(paths) {
        if let Some(reading) = read(role, path).await {
            readings.push(reading);
        }
    }
    group(readings)
}

#[cfg(test)]
mod tests;

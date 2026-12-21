//! Free space on every volume the system writes to, against the thresholds of `[storage]`.

use std::collections::BTreeMap;

use server_common::config::StorageConfig;

use super::finding::{Finding, Group};
use crate::layout::{Layout, Mode};
use crate::output::bytes;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Volume {
    pub(crate) mount: String,
    pub(crate) total: u64,
    pub(crate) available: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Target {
    pub(crate) label: String,
    pub(crate) path: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum DiskFacts {
    NotChecked(String),
    Known {
        volumes: Vec<Volume>,
        targets: Vec<Target>,
    },
}

fn normalize(path: &str) -> String {
    let mut text = path.replace('\\', "/");
    if let Some(rest) = text.strip_prefix("//?/") {
        text = rest.to_string();
    }
    if text.contains(':') {
        text = text.to_lowercase();
    }
    while text.len() > 1 && text.ends_with('/') {
        text.pop();
    }
    text
}

/// The volume with the longest mount point that contains `path`.
pub(crate) fn volume_of<'a>(path: &str, volumes: &'a [Volume]) -> Option<&'a Volume> {
    let path = normalize(path);
    volumes
        .iter()
        .filter(|volume| {
            let mount = normalize(&volume.mount);
            (mount == "/" && path.starts_with('/'))
                || path == mount
                || path.starts_with(&format!("{mount}/"))
        })
        .max_by_key(|volume| normalize(&volume.mount).len())
}

fn targets(layout: &Layout) -> Result<Vec<Target>, String> {
    let mut found = Vec::new();
    if let Some(paths) = &layout.paths {
        for (label, path) in [
            ("archive", &paths.archive),
            ("config", &paths.config),
            ("exports", &paths.exports),
            ("backups", &paths.backups),
            ("models", &paths.models),
        ] {
            if path.exists() {
                found.push(Target {
                    label: label.to_string(),
                    path: path.display().to_string(),
                });
            }
        }
    }
    for (number, folder) in layout.other_parts()? {
        if folder.exists() {
            found.push(Target {
                label: format!("storage part {number}"),
                path: folder.display().to_string(),
            });
        }
    }
    if layout.mode == Mode::Host
        && let Some(drive) = layout.vars.get("SystemDrive")
    {
        found.push(Target {
            label: "Docker's disk image on Docker Desktop".to_string(),
            path: format!("{}\\", drive.trim_end_matches(['\\', '/'])),
        });
    }
    Ok(found)
}

pub(crate) async fn gather(layout: &Layout) -> DiskFacts {
    let targets = match targets(layout) {
        Ok(targets) => targets,
        Err(reason) => return DiskFacts::NotChecked(reason),
    };
    if targets.is_empty() {
        return DiskFacts::NotChecked(
            "no data folder is visible from here; run hdctl doctor on the host".to_string(),
        );
    }
    match tokio::task::spawn_blocking(homedeck_system::list_volumes).await {
        Ok(Ok(list)) => DiskFacts::Known {
            volumes: list
                .into_iter()
                .map(|volume| Volume {
                    mount: volume.mount_point,
                    total: volume.total_bytes,
                    available: volume.available_bytes,
                })
                .collect(),
            targets,
        },
        Ok(Err(error)) => DiskFacts::NotChecked(format!("the volumes cannot be listed: {error}")),
        Err(_) => DiskFacts::NotChecked("the volume listing did not finish".to_string()),
    }
}

pub(crate) fn judge(facts: &DiskFacts, storage: &StorageConfig) -> Vec<Finding> {
    let group = Group::Disk;
    let (volumes, targets) = match facts {
        DiskFacts::Known { volumes, targets } => (volumes, targets),
        DiskFacts::NotChecked(reason) => {
            return vec![Finding::not_checked(
                "disk.space",
                group,
                "Disk space",
                reason.clone(),
            )];
        }
    };
    let mut by_volume: BTreeMap<&str, (&Volume, Vec<&str>)> = BTreeMap::new();
    let mut unmatched = Vec::new();
    for target in targets {
        match volume_of(&target.path, volumes).filter(|volume| volume.total > 0) {
            Some(volume) => by_volume
                .entry(volume.mount.as_str())
                .or_insert_with(|| (volume, Vec::new()))
                .1
                .push(target.label.as_str()),
            None => unmatched.push(target.label.as_str()),
        }
    }
    let mut findings = Vec::new();
    for (mount, (volume, labels)) in &by_volume {
        let percent = volume.available as f64 / volume.total as f64 * 100.0;
        let detail = format!(
            "{} free of {} ({percent:.1} %); holds {}",
            bytes(volume.available),
            bytes(volume.total),
            labels.join(", ")
        );
        let title = format!("Volume {mount}");
        let fix = "free space, safest first: docker image prune, then old backups; the runbook's \"A disk is full\" has the order";
        findings.push(if percent < storage.critical_free_percent {
            Finding::problem("disk.space", group, title, detail, fix)
        } else if percent < storage.warn_free_percent {
            Finding::warning("disk.space", group, title, detail, fix)
        } else {
            Finding::ok("disk.space", group, title, detail)
        });
    }
    if !unmatched.is_empty() {
        findings.push(Finding::not_checked(
            "disk.unmatched",
            group,
            "Disk space",
            format!("no volume found for {}", unmatched.join(", ")),
        ));
    }
    findings
}

#[cfg(test)]
mod tests;

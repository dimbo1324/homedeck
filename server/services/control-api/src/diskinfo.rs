use std::path::PathBuf;

use server_common::api::DiskUsage;

/// Total and free bytes of the volume holding `path`; `None` where the platform call is not
/// available or the path cannot be read.
pub(crate) async fn usage(path: PathBuf) -> Option<DiskUsage> {
    tokio::task::spawn_blocking(move || measure(&path))
        .await
        .ok()
        .flatten()
}

#[cfg(unix)]
fn measure(path: &std::path::Path) -> Option<DiskUsage> {
    let stats = nix::sys::statvfs::statvfs(path).ok()?;
    let unit = u64::try_from(stats.fragment_size()).ok()?;
    let blocks = u64::try_from(stats.blocks()).ok()?;
    let available = u64::try_from(stats.blocks_available()).ok()?;
    Some(DiskUsage {
        path: path.display().to_string(),
        total_bytes: blocks.saturating_mul(unit),
        free_bytes: available.saturating_mul(unit),
    })
}

#[cfg(not(unix))]
fn measure(_path: &std::path::Path) -> Option<DiskUsage> {
    None
}

#[cfg(test)]
mod tests;

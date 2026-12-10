//! System configuration values, memory and volumes.
#![allow(unsafe_code)]

use std::ffi::{CString, c_int};
use std::fs;
use std::mem::MaybeUninit;
use std::path::Path;

use super::live::io_error;
use super::mounts::{Mount, parse_mounts};
use super::proc_parse::{parse_cpu_ticks, parse_meminfo};
use crate::model::{CpuTicks, HostInfo, SystemError, VolumeInfo};

const MOUNTS_PATH: &str = "/proc/self/mounts";

/// A `sysconf` value that must be positive.
fn configured(name: c_int) -> Option<u64> {
    // SAFETY: `sysconf` takes no pointers; an unknown name only returns -1.
    let value = unsafe { libc::sysconf(name) };
    u64::try_from(value).ok().filter(|&value| value > 0)
}

pub(super) fn ticks_per_second() -> Option<u64> {
    configured(libc::_SC_CLK_TCK)
}

pub(super) fn effective_uid() -> u32 {
    // SAFETY: takes no arguments and cannot fail.
    unsafe { libc::geteuid() }
}

pub(crate) fn cpu_ticks() -> Option<CpuTicks> {
    parse_cpu_ticks(&fs::read_to_string("/proc/stat").ok()?)
}

pub(crate) fn host() -> HostInfo {
    let (total_memory_bytes, available_memory_bytes) = fs::read_to_string("/proc/meminfo")
        .map(|meminfo| parse_meminfo(&meminfo))
        .unwrap_or_default();
    HostInfo {
        logical_cpus: configured(libc::_SC_NPROCESSORS_ONLN)
            .and_then(|count| u32::try_from(count).ok())
            .unwrap_or(1),
        total_memory_bytes,
        available_memory_bytes,
    }
}

/// `None` for a mount point the current user cannot query or that has no size.
#[allow(
    clippy::unnecessary_cast,
    reason = "the statvfs field widths differ between Linux targets"
)]
fn measure(mount: Mount) -> Option<VolumeInfo> {
    let path = CString::new(mount.mount_point.as_str()).ok()?;
    let mut stats = MaybeUninit::<libc::statvfs>::uninit();
    // SAFETY: `path` is NUL-terminated and `stats` is writable storage for one
    // `statvfs`.
    if unsafe { libc::statvfs(path.as_ptr(), stats.as_mut_ptr()) } != 0 {
        return None;
    }
    // SAFETY: `statvfs` returned success, so it filled the structure.
    let stats = unsafe { stats.assume_init() };
    let block = stats.f_frsize as u64;
    let total_bytes = (stats.f_blocks as u64).saturating_mul(block);
    (total_bytes > 0).then(|| VolumeInfo {
        total_bytes,
        available_bytes: (stats.f_bavail as u64).saturating_mul(block),
        mount_point: mount.mount_point,
        file_system: Some(mount.file_system),
    })
}

pub(crate) fn volumes() -> Result<Vec<VolumeInfo>, SystemError> {
    let path = Path::new(MOUNTS_PATH);
    let text = fs::read_to_string(path).map_err(|source| io_error(path, source))?;
    Ok(parse_mounts(&text)
        .into_iter()
        .filter_map(measure)
        .collect())
}

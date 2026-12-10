//! Processor count, memory and mounted volumes.
#![allow(unsafe_code)]

use std::ffi::{CStr, c_int, c_void};
use std::io;

use super::{byte_len, c_chars_to_string};
use crate::hostload::mach_ticks;
use crate::model::{CpuTicks, HostInfo, SystemError, VolumeInfo};

const MEMORY_SIZE_NAME: &CStr = c"hw.memsize";
/// Room for volumes mounted between the count and the fetch.
const MOUNT_SLACK: usize = 8;
/// Kernel-provided file systems that hold no user data.
const PSEUDO_TYPES: [&str; 2] = ["devfs", "autofs"];

fn configured(name: c_int) -> Option<u64> {
    // SAFETY: `sysconf` takes no pointers; an unknown name only returns -1.
    let value = unsafe { libc::sysconf(name) };
    u64::try_from(value).ok().filter(|&value| value > 0)
}

fn total_memory() -> Option<u64> {
    let mut value = 0u64;
    let mut size = size_of::<u64>();
    // SAFETY: the name is NUL-terminated, `value` provides the `size` writable bytes
    // declared, and nothing is being set.
    let status = unsafe {
        libc::sysctlbyname(
            MEMORY_SIZE_NAME.as_ptr(),
            (&raw mut value).cast::<c_void>(),
            &mut size,
            std::ptr::null_mut(),
            0,
        )
    };
    (status == 0 && size == size_of::<u64>()).then_some(value)
}

/// Free and inactive pages: what can be handed out without swapping.
#[allow(
    deprecated,
    reason = "libc points to the mach2 crate, a dependency not worth one call"
)]
fn available_memory() -> Option<u64> {
    use std::sync::OnceLock;

    // Each `mach_host_self` call adds a reference to the port, so it is taken once.
    static HOST: OnceLock<libc::mach_port_t> = OnceLock::new();
    // SAFETY: takes no arguments.
    let host = *HOST.get_or_init(|| unsafe { libc::mach_host_self() });
    // SAFETY: vm_statistics64 consists solely of integers, for which all-zero bytes are
    // a valid value.
    let mut statistics: libc::vm_statistics64 = unsafe { std::mem::zeroed() };
    let mut count = libc::HOST_VM_INFO64_COUNT;
    // SAFETY: `statistics` has room for the `count` integers `HOST_VM_INFO64` writes,
    // and `count` is a valid in/out pointer.
    let status = unsafe {
        libc::host_statistics64(
            host,
            libc::HOST_VM_INFO64,
            (&raw mut statistics).cast(),
            &mut count,
        )
    };
    if status != libc::KERN_SUCCESS {
        return None;
    }
    let pages = u64::from(statistics.free_count) + u64::from(statistics.inactive_count);
    pages.checked_mul(configured(libc::_SC_PAGESIZE)?)
}

#[allow(
    deprecated,
    reason = "libc points to the mach2 crate, a dependency not worth one call"
)]
pub(crate) fn cpu_ticks() -> Option<CpuTicks> {
    use std::sync::OnceLock;

    static HOST: OnceLock<libc::mach_port_t> = OnceLock::new();
    // SAFETY: takes no arguments.
    let host = *HOST.get_or_init(|| unsafe { libc::mach_host_self() });
    let mut load = libc::host_cpu_load_info {
        cpu_ticks: [0; libc::CPU_STATE_MAX as usize],
    };
    let mut count = libc::HOST_CPU_LOAD_INFO_COUNT;
    // SAFETY: `load` has room for the `count` integers `HOST_CPU_LOAD_INFO` writes, and
    // `count` is a valid in/out pointer.
    let status = unsafe {
        libc::host_statistics(
            host,
            libc::HOST_CPU_LOAD_INFO,
            (&raw mut load).cast(),
            &mut count,
        )
    };
    if status != libc::KERN_SUCCESS {
        return None;
    }
    let state = |index: c_int| load.cpu_ticks[usize::try_from(index).unwrap_or(0)];
    Some(mach_ticks([
        state(libc::CPU_STATE_USER),
        state(libc::CPU_STATE_SYSTEM),
        state(libc::CPU_STATE_IDLE),
        state(libc::CPU_STATE_NICE),
    ]))
}

pub(crate) fn host() -> HostInfo {
    HostInfo {
        logical_cpus: configured(libc::_SC_NPROCESSORS_ONLN)
            .and_then(|count| u32::try_from(count).ok())
            .unwrap_or(1),
        total_memory_bytes: total_memory(),
        available_memory_bytes: available_memory(),
    }
}

/// `None` for network and pseudo file systems, volumes macOS hides from the user, and
/// empty ones.
fn describe(stats: &libc::statfs) -> Option<VolumeInfo> {
    let flags = stats.f_flags as c_int;
    let file_system = c_chars_to_string(&stats.f_fstypename);
    if flags & libc::MNT_LOCAL == 0
        || flags & libc::MNT_DONTBROWSE != 0
        || PSEUDO_TYPES.contains(&file_system.as_str())
    {
        return None;
    }
    let block = u64::from(stats.f_bsize);
    let total_bytes = stats.f_blocks.saturating_mul(block);
    (total_bytes > 0).then(|| VolumeInfo {
        mount_point: c_chars_to_string(&stats.f_mntonname),
        total_bytes,
        available_bytes: stats.f_bavail.saturating_mul(block),
        file_system: Some(file_system),
    })
}

/// `MNT_NOWAIT` returns the kernel's cached figures, so no file system is asked and an
/// unreachable one cannot stall the call.
pub(crate) fn volumes() -> Result<Vec<VolumeInfo>, SystemError> {
    let failed = || SystemError::Os {
        call: "getfsstat",
        source: io::Error::last_os_error(),
    };
    // SAFETY: a null buffer of size zero asks only for the number of mounts.
    let count = unsafe { libc::getfsstat(std::ptr::null_mut(), 0, libc::MNT_NOWAIT) };
    let count = usize::try_from(count).map_err(|_| failed())?;
    // SAFETY: statfs consists solely of integers and character arrays, for which
    // all-zero bytes are a valid value.
    let empty: libc::statfs = unsafe { std::mem::zeroed() };
    let mut buffer = vec![empty; count + MOUNT_SLACK];
    // SAFETY: `buffer` holds `byte_len(&buffer)` writable bytes of `statfs`.
    let filled =
        unsafe { libc::getfsstat(buffer.as_mut_ptr(), byte_len(&buffer), libc::MNT_NOWAIT) };
    let filled = usize::try_from(filled).map_err(|_| failed())?;
    Ok(buffer.iter().take(filled).filter_map(describe).collect())
}

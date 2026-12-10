//! The processes, ports, volumes and autostart entries of this machine, and a small set
//! of guarded actions on processes, through each operating system's own interfaces:
//! `/proc` and pidfds on Linux, Win32 on Windows, libproc and sysctl on macOS.
//!
//! Nothing here opens a connection. A process the current user may not inspect is still
//! listed, with the fields the OS withheld left `None`.
//!
//! The only way to change anything is [`verify_target`] followed by
//! [`VerifiedTarget::perform`], or [`verify_autostart`] followed by
//! [`VerifiedAutostart::set_enabled`]; everything else reads. Elevation is never requested.

mod action;
mod autostart;
mod elevation;
mod gpu;
mod hostload;
mod join;
mod keepawake;
mod model;
mod protection;
mod sampler;
mod tree;

#[cfg(any(windows, test))]
mod freeze;
#[cfg(any(target_os = "linux", test))]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(any(target_os = "linux", target_os = "macos"))]
mod unix;
#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
mod unsupported;
#[cfg(windows)]
mod windows;

#[cfg(target_os = "linux")]
use linux as platform;
#[cfg(target_os = "macos")]
use macos as platform;
#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
use unsupported as platform;
#[cfg(windows)]
use windows as platform;

use std::time::{SystemTime, UNIX_EPOCH};

pub use action::{
    ActionError, ActionOutcome, PriorityLevel, ProcessAction, ProcessIdentity, VerifiedTarget,
    is_running, process_tree, verify_target,
};
pub use autostart::{
    AutostartChange, AutostartEntry, AutostartError, AutostartRef, ToggleBlock, VerifiedAutostart,
    list_autostart, verify_autostart,
};
pub use elevation::is_elevated;
pub use gpu::{GpuLoad, GpuSampler};
pub use hostload::{HostCpuSampler, HostMemory, host_memory};
pub use keepawake::KeepAwake;
pub use model::{
    PortInfo, ProcessInfo, Protection, Protocol, SystemError, SystemSnapshot, VolumeInfo,
};
pub use sampler::{ProcessSample, Sampler};

/// Every visible process, sorted by pid, each with the protection that applies to it.
pub fn list_processes() -> Result<Vec<ProcessInfo>, SystemError> {
    let mut processes = protection::classify(
        platform::processes()?,
        std::process::id(),
        protection::HOST_RULES,
    );
    join::sort_processes(&mut processes);
    Ok(processes)
}

/// Every TCP and UDP socket, IPv4 and IPv6, sorted by protocol, local port and local
/// address, with the owning process's name filled in where the pid is known.
pub fn list_ports() -> Result<Vec<PortInfo>, SystemError> {
    let processes = list_processes()?;
    Ok(join::finish_ports(platform::sockets()?, &processes))
}

/// Processes and ports read together, so the port list's names come from the same
/// process list the snapshot carries.
pub fn snapshot() -> Result<SystemSnapshot, SystemError> {
    let processes = list_processes()?;
    let ports = join::finish_ports(platform::sockets()?, &processes);
    let host = platform::host();
    Ok(SystemSnapshot {
        processes,
        ports,
        taken_at_unix: unix_now(),
        logical_cpus: host.logical_cpus,
        total_memory_bytes: host.total_memory_bytes,
        available_memory_bytes: host.available_memory_bytes,
    })
}

/// The processors of the whole machine, which [`Sampler::sample`] divides by.
pub fn logical_cpus() -> u32 {
    platform::host().logical_cpus
}

/// The mounted local volumes, sorted by mount point. Network file systems are left out,
/// since asking one for its free space goes over the network.
pub fn list_volumes() -> Result<Vec<VolumeInfo>, SystemError> {
    let mut volumes = platform::volumes()?;
    volumes.sort_by(|left, right| left.mount_point.cmp(&right.mount_point));
    Ok(volumes)
}

fn unix_now() -> i64 {
    match SystemTime::now().duration_since(UNIX_EPOCH) {
        Ok(after) => i64::try_from(after.as_secs()).unwrap_or(i64::MAX),
        Err(before) => i64::try_from(before.duration().as_secs()).map_or(i64::MIN, |secs| -secs),
    }
}

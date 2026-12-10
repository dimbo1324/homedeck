//! Processor count and physical memory.
#![allow(unsafe_code)]

use windows_sys::Win32::Foundation::{FALSE, FILETIME};
use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows_sys::Win32::System::Threading::{
    ALL_PROCESSOR_GROUPS, GetActiveProcessorCount, GetSystemTimes,
};

use super::handle::struct_size;
use crate::hostload::windows_ticks;
use crate::model::{CpuTicks, HostInfo};

fn as_u64(time: FILETIME) -> u64 {
    (u64::from(time.dwHighDateTime) << 32) | u64::from(time.dwLowDateTime)
}

pub(crate) fn cpu_ticks() -> Option<CpuTicks> {
    let (mut idle, mut kernel, mut user) = (
        FILETIME::default(),
        FILETIME::default(),
        FILETIME::default(),
    );
    // SAFETY: the three arguments are valid, writable FILETIMEs.
    let read = unsafe { GetSystemTimes(&mut idle, &mut kernel, &mut user) } != FALSE;
    read.then(|| windows_ticks(as_u64(idle), as_u64(kernel), as_u64(user)))
}

pub(crate) fn host() -> HostInfo {
    // SAFETY: no pointer arguments.
    let logical_cpus = unsafe { GetActiveProcessorCount(ALL_PROCESSOR_GROUPS) };
    let mut memory = MEMORYSTATUSEX {
        dwLength: struct_size::<MEMORYSTATUSEX>(),
        ..Default::default()
    };
    // SAFETY: `memory` is a valid, writable MEMORYSTATUSEX with `dwLength` set as the
    // call requires.
    let read = unsafe { GlobalMemoryStatusEx(&mut memory) } != FALSE;
    HostInfo {
        logical_cpus: logical_cpus.max(1),
        total_memory_bytes: read.then_some(memory.ullTotalPhys),
        available_memory_bytes: read.then_some(memory.ullAvailPhys),
    }
}

use crate::action::{ActionError, PinnedProcess, PriorityLevel, ProcessAction, ProcessIdentity};
use crate::autostart::{AutostartEntry, AutostartError};
use crate::join::RawSocket;
use crate::model::{CpuTicks, HostInfo, SystemError, VolumeInfo};
use crate::protection::RawProcess;

pub(crate) fn processes() -> Result<Vec<RawProcess>, SystemError> {
    Err(SystemError::Unsupported)
}

pub(crate) fn sockets() -> Result<Vec<RawSocket>, SystemError> {
    Err(SystemError::Unsupported)
}

pub(crate) fn host() -> HostInfo {
    HostInfo {
        logical_cpus: 1,
        total_memory_bytes: None,
        available_memory_bytes: None,
    }
}

pub(crate) fn cpu_ticks() -> Option<CpuTicks> {
    None
}

pub(crate) fn volumes() -> Result<Vec<VolumeInfo>, SystemError> {
    Err(SystemError::Unsupported)
}

pub(crate) fn autostart() -> Result<Vec<AutostartEntry>, SystemError> {
    Err(SystemError::Unsupported)
}

pub(crate) fn set_autostart_enabled(_: &AutostartEntry, _: bool) -> Result<(), AutostartError> {
    Err(AutostartError::Unsupported)
}

/// There is no way to hold a process here, so no value of this type exists.
pub(crate) enum Pinned {}

impl PinnedProcess for Pinned {
    fn started_at_ms(&self) -> Option<u64> {
        match *self {}
    }

    fn has_exited(&self) -> Result<bool, ActionError> {
        match *self {}
    }

    fn apply(&self, _action: ProcessAction) -> Result<(), ActionError> {
        match *self {}
    }

    fn priority(&self) -> Result<PriorityLevel, ActionError> {
        match *self {}
    }

    fn set_priority_level(&self, _level: PriorityLevel) -> Result<(), ActionError> {
        match *self {}
    }
}

pub(crate) fn pin(_pid: u32, _action: ProcessAction) -> Result<Pinned, ActionError> {
    Err(ActionError::Unsupported)
}

pub(crate) fn is_running(_identity: ProcessIdentity) -> bool {
    false
}

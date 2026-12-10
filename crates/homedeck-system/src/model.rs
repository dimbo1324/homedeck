use serde::Serialize;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ProcessInfo {
    pub pid: u32,
    pub parent_pid: Option<u32>,
    pub name: String,
    pub exe_path: Option<String>,
    pub memory_bytes: Option<u64>,
    pub threads: Option<u32>,
    /// Unix epoch milliseconds. With `pid` it identifies one process across pid reuse.
    pub started_at_ms: Option<u64>,
    /// User plus kernel time since the process started.
    pub cpu_time_ms: Option<u64>,
    /// Cumulative. Linux and macOS count storage traffic; the Windows counters cover all
    /// I/O of the process, including network and device transfers.
    pub disk_read_bytes: Option<u64>,
    /// Cumulative, with the same per-OS meaning as `disk_read_bytes`.
    pub disk_written_bytes: Option<u64>,
    /// `None` means process actions are allowed.
    pub protection: Option<Protection>,
}

impl ProcessInfo {
    /// A process of which only the pid and name are known.
    #[cfg(any(windows, test))]
    pub(crate) fn bare(pid: u32, name: String) -> Self {
        Self {
            pid,
            parent_pid: None,
            name,
            exe_path: None,
            memory_bytes: None,
            threads: None,
            started_at_ms: None,
            cpu_time_ms: None,
            disk_read_bytes: None,
            disk_written_bytes: None,
            protection: None,
        }
    }
}

/// Why homedeck refuses to act on a process.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Protection {
    /// Part of the operating system or critical to the session.
    System,
    /// homedeck itself, its descendants and its ancestors.
    Own,
    /// Not provably owned by the current user.
    OtherUser,
    /// The start time is unavailable, so the process cannot be told apart from a later
    /// one that reuses its pid.
    Unidentified,
}

impl std::fmt::Display for Protection {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(match self {
            Self::System => "system",
            Self::Own => "own",
            Self::OtherUser => "other_user",
            Self::Unidentified => "unidentified",
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Protocol {
    Tcp,
    Udp,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PortInfo {
    pub protocol: Protocol,
    pub ip_version: u8,
    pub local_address: String,
    pub local_port: u16,
    pub remote_address: Option<String>,
    pub remote_port: Option<u16>,
    pub state: Option<String>,
    pub pid: Option<u32>,
    pub process_name: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SystemSnapshot {
    pub processes: Vec<ProcessInfo>,
    pub ports: Vec<PortInfo>,
    pub taken_at_unix: i64,
    pub logical_cpus: u32,
    pub total_memory_bytes: Option<u64>,
    pub available_memory_bytes: Option<u64>,
}

/// Machine-wide figures, as the platform layer reports them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct HostInfo {
    pub(crate) logical_cpus: u32,
    pub(crate) total_memory_bytes: Option<u64>,
    pub(crate) available_memory_bytes: Option<u64>,
}

/// Cumulative processor time as one OS counter reports it, in that counter's own unit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct CpuTicks {
    pub(crate) busy: u64,
    pub(crate) total: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct VolumeInfo {
    pub mount_point: String,
    pub total_bytes: u64,
    /// Space available to the current user, which quotas and reserved blocks can make
    /// smaller than the free space of the volume.
    pub available_bytes: u64,
    pub file_system: Option<String>,
}

#[derive(Debug, thiserror::Error)]
pub enum SystemError {
    #[error("cannot read {path}: {source}")]
    Io {
        path: String,
        #[source]
        source: std::io::Error,
    },
    #[error("{call} failed: {source}")]
    Os {
        call: &'static str,
        #[source]
        source: std::io::Error,
    },
    #[error("{call} did not settle on a buffer size after {attempts} attempts")]
    BufferRace { call: &'static str, attempts: u32 },
    #[error("system inspection is not supported on this operating system")]
    Unsupported,
    #[error("{what} is not available: {reason}")]
    Unavailable { what: &'static str, reason: String },
}

pub(crate) const IPV4: u8 = 4;
pub(crate) const IPV6: u8 = 6;

pub(crate) const STATE_LISTEN: &str = "LISTEN";
pub(crate) const STATE_ESTABLISHED: &str = "ESTABLISHED";
pub(crate) const STATE_TIME_WAIT: &str = "TIME_WAIT";
pub(crate) const STATE_CLOSE_WAIT: &str = "CLOSE_WAIT";
pub(crate) const STATE_SYN_SENT: &str = "SYN_SENT";
pub(crate) const STATE_SYN_RECEIVED: &str = "SYN_RECEIVED";
pub(crate) const STATE_FIN_WAIT_1: &str = "FIN_WAIT_1";
pub(crate) const STATE_FIN_WAIT_2: &str = "FIN_WAIT_2";
pub(crate) const STATE_CLOSING: &str = "CLOSING";
pub(crate) const STATE_LAST_ACK: &str = "LAST_ACK";
pub(crate) const STATE_CLOSED: &str = "CLOSED";

//! What the machine this service runs on can do: processor threads, memory, an NVIDIA card,
//! a local model. HomeDeck Server runs on a laptop with an RTX 3050 and on a PC without any
//! NVIDIA card alike (owner decision 2026-12-20, Q71); a worker sizes its work from this,
//! and every value can be set by hand when detection is wrong.
//!
//! | Variable | Meaning | Default |
//! |---|---|---|
//! | `HOMEDECK_CPUS` | threads the service may use | what the container is given |
//! | `HOMEDECK_MEMORY_MB` | memory the service may use | the container's limit, else the machine's |
//! | `HOMEDECK_GPU` | `auto`, `none`, or `<name>:<MB>` | `auto`: asks `nvidia-smi` |
//! | `HOMEDECK_LOCAL_MODEL` | `on` when Ollama runs beside the services | `off` |

use std::process::{Command, Stdio};
use std::sync::LazyLock;
use std::time::{Duration, Instant};

use serde::Serialize;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Gpu {
    pub name: String,
    pub memory_mb: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Machine {
    pub cpus: usize,
    pub memory_mb: Option<u64>,
    pub gpu: Option<Gpu>,
    /// A local model is served (Ollama behind LiteLLM's `local-small` and `smart-local`).
    /// Without one, a `local_only` chat is never given to a model at all.
    pub local_model: bool,
}

static CURRENT: LazyLock<Machine> = LazyLock::new(Machine::detect);

/// This machine, detected once.
pub fn current() -> &'static Machine {
    &CURRENT
}

impl Machine {
    pub fn detect() -> Self {
        Self::from_sources(&|name| std::env::var(name).ok(), &Probes::system())
    }

    fn from_sources(env: &dyn Fn(&str) -> Option<String>, probes: &Probes) -> Self {
        let set = |name: &str| {
            env(name)
                .map(|value| value.trim().to_string())
                .filter(|value| !value.is_empty())
        };
        let cpus = set("HOMEDECK_CPUS")
            .and_then(|value| value.parse::<usize>().ok())
            .filter(|cpus| *cpus > 0)
            .unwrap_or_else(|| (probes.cpus)());
        let memory_mb = set("HOMEDECK_MEMORY_MB")
            .and_then(|value| value.parse::<u64>().ok())
            .or_else(|| (probes.memory_mb)());
        let gpu = match set("HOMEDECK_GPU").as_deref() {
            None | Some("auto") => (probes.gpu)(),
            Some("none") => None,
            Some(declared) => parse_gpu(declared),
        };
        let local_model = set("HOMEDECK_LOCAL_MODEL").is_some_and(|value| value == "on");
        Self {
            cpus,
            memory_mb,
            gpu,
            local_model,
        }
    }

    /// Threads for a CPU-heavy worker, leaving `keep` for everything else on the machine.
    pub fn worker_threads(&self, keep: usize) -> usize {
        self.cpus.saturating_sub(keep).max(1)
    }

    /// The card's memory, 0 without a card.
    pub fn gpu_memory_mb(&self) -> u64 {
        self.gpu.as_ref().map_or(0, |gpu| gpu.memory_mb)
    }
}

/// `<name>,<MB>` as `nvidia-smi --format=csv,noheader,nounits` prints it, or `<name>:<MB>`.
fn parse_gpu(line: &str) -> Option<Gpu> {
    let (name, memory) = line.rsplit_once([':', ','])?;
    let memory_mb = memory.trim().parse().ok()?;
    let name = name.trim();
    (!name.is_empty() && memory_mb > 0).then(|| Gpu {
        name: name.to_string(),
        memory_mb,
    })
}

struct Probes {
    cpus: fn() -> usize,
    memory_mb: fn() -> Option<u64>,
    gpu: fn() -> Option<Gpu>,
}

impl Probes {
    fn system() -> Self {
        Self {
            cpus: || std::thread::available_parallelism().map_or(1, std::num::NonZero::get),
            memory_mb: system_memory_mb,
            gpu: nvidia_smi,
        }
    }
}

/// The container's limit (cgroup v2), else the machine's memory (Linux); unknown elsewhere.
fn system_memory_mb() -> Option<u64> {
    let limit = std::fs::read_to_string("/sys/fs/cgroup/memory.max")
        .ok()
        .and_then(|text| text.trim().parse::<u64>().ok());
    if let Some(bytes) = limit {
        return Some(bytes / (1024 * 1024));
    }
    let meminfo = std::fs::read_to_string("/proc/meminfo").ok()?;
    let kib: u64 = meminfo
        .lines()
        .find_map(|line| line.strip_prefix("MemTotal:"))?
        .trim()
        .trim_end_matches("kB")
        .trim()
        .parse()
        .ok()?;
    Some(kib / 1024)
}

/// The first NVIDIA card. In a container `nvidia-smi` is there only when the card was given
/// to it (`compose.gpu.yaml`), which is exactly when the card can be used.
fn nvidia_smi() -> Option<Gpu> {
    let mut child = Command::new("nvidia-smi")
        .args([
            "--query-gpu=name,memory.total",
            "--format=csv,noheader,nounits",
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => break,
            Ok(Some(_)) | Err(_) => return None,
            Ok(None) if Instant::now() > deadline => {
                // Nothing to report if the child cannot be killed: it is not ours to wait on.
                let _ = child.kill();
                return None;
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(50)),
        }
    }
    let mut out = String::new();
    std::io::Read::read_to_string(&mut child.stdout.take()?, &mut out).ok()?;
    out.lines().find_map(parse_gpu)
}

#[cfg(test)]
mod tests;

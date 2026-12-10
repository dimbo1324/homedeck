use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use homedeck_system::Sampler;

use crate::model::{ProcessKind, ProcessLoad, ResourceSample};
use crate::tools::host_memory;

const MEMORY_REFRESH: Duration = Duration::from_secs(5);

/// Machine and per-process load while a run works. The first sample has no rates: they
/// come from the difference between two readings.
pub struct ResourceMonitor {
    sampler: Sampler,
    logical_cpus: u32,
    memory: (Option<u64>, Option<u64>),
    memory_read: Option<Instant>,
}

impl Default for ResourceMonitor {
    fn default() -> Self {
        Self::new()
    }
}

impl ResourceMonitor {
    pub fn new() -> Self {
        Self {
            sampler: Sampler::default(),
            logical_cpus: homedeck_system::logical_cpus().max(1),
            memory: (None, None),
            memory_read: None,
        }
    }

    /// `processes` are the `(job, pid, kind)` triples of the processes working for the
    /// run. The machine's CPU share is the sum of every process's, capped at 100.
    pub fn sample(&mut self, processes: &[(usize, u32, ProcessKind)]) -> ResourceSample {
        let now = Instant::now();
        let samples = homedeck_system::list_processes()
            .map(|listed| self.sampler.sample(listed, now, self.logical_cpus))
            .unwrap_or_default();
        let shares: Vec<f32> = samples
            .iter()
            .filter_map(|sample| sample.cpu_percent)
            .collect();
        let cpu_percent = (!shares.is_empty()).then(|| shares.iter().sum::<f32>().min(100.0));

        if self
            .memory_read
            .is_none_or(|read| now.duration_since(read) >= MEMORY_REFRESH)
        {
            self.memory = host_memory();
            self.memory_read = Some(now);
        }

        let loads = processes
            .iter()
            .map(|&(job, pid, kind)| {
                let found = samples.iter().find(|sample| sample.info.pid == pid);
                ProcessLoad {
                    job,
                    pid,
                    kind,
                    cpu_percent: found.and_then(|sample| sample.cpu_percent),
                    memory_bytes: found.and_then(|sample| sample.info.memory_bytes),
                }
            })
            .collect();

        ResourceSample {
            at_unix_ms: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |elapsed| {
                    i64::try_from(elapsed.as_millis()).unwrap_or(i64::MAX)
                }),
            cpu_percent,
            logical_cpus: self.logical_cpus,
            memory_total_bytes: self.memory.0,
            memory_available_bytes: self.memory.1,
            gpu_percent: None,
            gpu_memory_bytes: None,
            processes: loads,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sample_reports_the_machine_and_the_asked_process() {
        let mut monitor = ResourceMonitor::new();
        let own = std::process::id();
        let first = monitor.sample(&[(0, own, ProcessKind::Engine)]);
        assert!(first.logical_cpus >= 1);
        assert_eq!(first.processes.len(), 1);
        assert_eq!(first.processes[0].pid, own);
        assert!(first.processes[0].memory_bytes.is_some());
        assert_eq!(first.gpu_percent, None);
        assert!(first.at_unix_ms > 0);

        std::thread::sleep(Duration::from_millis(150));
        let second = monitor.sample(&[
            (0, own, ProcessKind::Engine),
            (1, u32::MAX, ProcessKind::Ffmpeg),
        ]);
        assert_eq!(second.processes.len(), 2);
        assert_eq!(second.processes[1].memory_bytes, None);
        if let Some(cpu) = second.cpu_percent {
            assert!((0.0..=100.0).contains(&cpu));
        }
    }
}

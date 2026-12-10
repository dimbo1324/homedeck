use std::time::{Instant, SystemTime, UNIX_EPOCH};

use homedeck_system::{GpuSampler, HostCpuSampler, Sampler};

use crate::model::{ProcessKind, ProcessLoad, ResourceSample};
use crate::tools::host_memory;

/// Machine and per-process load while a run works. The first sample has no rates: they
/// come from the difference between two readings. GPU load is read on Windows only.
pub struct ResourceMonitor {
    sampler: Sampler,
    host_cpu: HostCpuSampler,
    gpu: GpuSampler,
    logical_cpus: u32,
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
            host_cpu: HostCpuSampler::new(),
            gpu: GpuSampler::new(),
            logical_cpus: homedeck_system::logical_cpus().max(1),
        }
    }

    /// `processes` are the `(job, pid, kind)` triples of the processes working for the
    /// run.
    pub fn sample(&mut self, processes: &[(usize, u32, ProcessKind)]) -> ResourceSample {
        let now = Instant::now();
        let samples = homedeck_system::list_processes()
            .map(|listed| self.sampler.sample(listed, now, self.logical_cpus))
            .unwrap_or_default();
        let cpu_percent = self.host_cpu.sample();
        let memory = host_memory();
        let gpu = self.gpu.sample();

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
            memory_total_bytes: memory.0,
            memory_available_bytes: memory.1,
            gpu_percent: gpu.map(|load| load.utilization_percent),
            gpu_memory_bytes: gpu.and_then(|load| {
                match (load.dedicated_used_bytes, load.shared_used_bytes) {
                    (None, None) => None,
                    (dedicated, shared) => Some(dedicated.unwrap_or(0) + shared.unwrap_or(0)),
                }
            }),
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
        if !cfg!(windows) {
            assert_eq!(first.gpu_percent, None);
        }
        assert!(first.at_unix_ms > 0);

        std::thread::sleep(std::time::Duration::from_millis(150));
        let second = monitor.sample(&[
            (0, own, ProcessKind::Engine),
            (1, u32::MAX, ProcessKind::Ffmpeg),
        ]);
        assert_eq!(second.processes.len(), 2);
        assert_eq!(second.processes[1].memory_bytes, None);
        if let Some(cpu) = second.cpu_percent {
            assert!((0.0..=100.0).contains(&cpu));
        }
        if let Some(gpu) = second.gpu_percent {
            assert!((0.0..=100.0).contains(&gpu));
        }
        if let (Some(total), Some(available)) =
            (second.memory_total_bytes, second.memory_available_bytes)
        {
            assert!(total >= available);
        }
    }
}

#[cfg(test)]
mod extra_tests;

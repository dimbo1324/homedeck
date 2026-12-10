//! Machine-wide processor load and physical memory, without walking the process table.

use serde::Serialize;

use crate::model::CpuTicks;
use crate::platform;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct HostMemory {
    pub total_bytes: Option<u64>,
    pub available_bytes: Option<u64>,
}

/// Total and available physical memory; a figure the OS does not report is `None`.
pub fn host_memory() -> HostMemory {
    let host = platform::host();
    HostMemory {
        total_bytes: host.total_memory_bytes,
        available_bytes: host.available_memory_bytes,
    }
}

/// Machine-wide processor load between two calls to [`HostCpuSampler::sample`].
#[derive(Debug, Default)]
pub struct HostCpuSampler {
    previous: Option<CpuTicks>,
}

impl HostCpuSampler {
    pub fn new() -> Self {
        Self::default()
    }

    /// Percent of processor time spent busy since the previous call, `0.0..=100.0`.
    /// `None` on the first call, where the OS offers no counters, and when no counter
    /// time passed between two calls.
    pub fn sample(&mut self) -> Option<f32> {
        let current = platform::cpu_ticks()?;
        let previous = self.previous.replace(current)?;
        busy_percent(previous, current)
    }
}

pub(crate) fn busy_percent(previous: CpuTicks, current: CpuTicks) -> Option<f32> {
    let total = current
        .total
        .checked_sub(previous.total)
        .filter(|&elapsed| elapsed > 0)?;
    let busy = current.busy.saturating_sub(previous.busy).min(total);
    Some((busy as f64 / total as f64 * 100.0) as f32)
}

/// `GetSystemTimes` reports kernel time including idle time.
#[cfg(any(windows, test))]
pub(crate) fn windows_ticks(idle: u64, kernel: u64, user: u64) -> CpuTicks {
    let total = kernel.saturating_add(user);
    CpuTicks {
        busy: total.saturating_sub(idle),
        total,
    }
}

/// The four `host_cpu_load_info` states: user, system, idle, nice.
#[cfg(any(target_os = "macos", test))]
pub(crate) fn mach_ticks(states: [u32; 4]) -> CpuTicks {
    let [user, system, idle, nice] = states.map(u64::from);
    let total = user + system + idle + nice;
    CpuTicks {
        busy: total - idle,
        total,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ticks(busy: u64, total: u64) -> CpuTicks {
        CpuTicks { busy, total }
    }

    #[test]
    fn half_busy() {
        assert_eq!(busy_percent(ticks(100, 200), ticks(150, 300)), Some(50.0));
    }

    #[test]
    fn fully_idle_and_fully_busy() {
        assert_eq!(busy_percent(ticks(10, 100), ticks(10, 200)), Some(0.0));
        assert_eq!(busy_percent(ticks(10, 100), ticks(110, 200)), Some(100.0));
    }

    #[test]
    fn no_elapsed_time_or_a_counter_going_backwards_is_none() {
        assert_eq!(busy_percent(ticks(1, 100), ticks(1, 100)), None);
        assert_eq!(busy_percent(ticks(1, 100), ticks(1, 50)), None);
    }

    #[test]
    fn busy_beyond_total_is_clamped() {
        assert_eq!(busy_percent(ticks(0, 0), ticks(500, 100)), Some(100.0));
    }

    #[test]
    fn busy_going_backwards_counts_as_zero() {
        assert_eq!(busy_percent(ticks(90, 100), ticks(80, 200)), Some(0.0));
    }

    #[test]
    fn windows_kernel_time_includes_idle() {
        let first = windows_ticks(700, 800, 200);
        assert_eq!(first, ticks(300, 1_000));
        let second = windows_ticks(1_200, 1_500, 500);
        assert_eq!(busy_percent(first, second), Some(50.0));
    }

    #[test]
    fn windows_ticks_saturate_and_never_report_negative_busy() {
        assert_eq!(windows_ticks(u64::MAX, u64::MAX, u64::MAX).busy, 0);
        assert_eq!(windows_ticks(0, u64::MAX, u64::MAX).total, u64::MAX);
        assert_eq!(windows_ticks(500, 100, 100), ticks(0, 200));
    }

    #[test]
    fn mach_states_do_not_overflow_at_the_u32_limit() {
        let max = u64::from(u32::MAX);
        assert_eq!(
            mach_ticks([u32::MAX, u32::MAX, u32::MAX, u32::MAX]),
            ticks(max * 3, max * 4)
        );
        assert_eq!(mach_ticks([0, 0, 0, 0]), ticks(0, 0));
    }

    #[test]
    fn identical_samples_with_zero_totals_are_none() {
        assert_eq!(busy_percent(ticks(0, 0), ticks(0, 0)), None);
    }

    #[test]
    fn mach_states_sum_with_nice_counted_busy() {
        assert_eq!(mach_ticks([10, 20, 60, 10]), ticks(40, 100));
    }

    #[test]
    fn first_sample_is_none_then_in_range_where_supported() {
        let mut sampler = HostCpuSampler::new();
        assert_eq!(sampler.sample(), None);
        if cfg!(any(windows, target_os = "linux")) {
            let mut reading = None;
            for _ in 0..50 {
                std::thread::sleep(std::time::Duration::from_millis(40));
                reading = sampler.sample();
                if reading.is_some() {
                    break;
                }
            }
            let percent = reading.expect("a second reading on a supported OS");
            assert!((0.0..=100.0).contains(&percent), "{percent}");
        }
    }

    #[test]
    fn memory_total_is_at_least_available() {
        let memory = host_memory();
        if cfg!(any(windows, target_os = "linux")) {
            let total = memory.total_bytes.expect("total memory");
            let available = memory.available_bytes.expect("available memory");
            assert!(total > 0 && total >= available);
        }
    }

    #[test]
    fn memory_serializes_with_snake_case_fields() {
        let json = serde_json::to_value(HostMemory {
            total_bytes: Some(2),
            available_bytes: None,
        })
        .unwrap();
        assert_eq!(json["total_bytes"], 2);
        assert!(json["available_bytes"].is_null());
    }
}

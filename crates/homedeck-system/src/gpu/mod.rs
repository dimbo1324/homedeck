//! GPU load from the Windows performance counters. Everywhere else, and wherever the
//! counters are absent, there is simply no reading.

#[cfg(any(windows, test))]
mod aggregate;
#[cfg(windows)]
mod pdh;

use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct GpuLoad {
    /// The busiest engine type, `0.0..=100.0`, as Task Manager reports it.
    pub utilization_percent: f32,
    pub dedicated_used_bytes: Option<u64>,
    pub shared_used_bytes: Option<u64>,
}

#[derive(Debug)]
pub struct GpuSampler {
    #[cfg(windows)]
    query: Option<pdh::Query>,
}

impl Default for GpuSampler {
    fn default() -> Self {
        Self::new()
    }
}

impl GpuSampler {
    /// Opens the counters and takes a first reading, so the next [`sample`](Self::sample)
    /// already covers an interval.
    pub fn new() -> Self {
        Self {
            #[cfg(windows)]
            query: pdh::Query::open(),
        }
    }

    /// `None` off Windows, when the counters do not exist, and when no reading is valid
    /// yet.
    pub fn sample(&mut self) -> Option<GpuLoad> {
        #[cfg(windows)]
        {
            self.query.as_mut()?.sample()
        }
        #[cfg(not(windows))]
        {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sampling_never_panics_and_stays_in_range() {
        let mut sampler = GpuSampler::new();
        for _ in 0..3 {
            std::thread::sleep(std::time::Duration::from_millis(200));
            if let Some(load) = sampler.sample() {
                assert!((0.0..=100.0).contains(&load.utilization_percent));
            }
        }
        if !cfg!(windows) {
            assert!(sampler.sample().is_none());
        }
    }

    #[test]
    fn load_serializes_with_snake_case_fields() {
        let json = serde_json::to_value(GpuLoad {
            utilization_percent: 12.5,
            dedicated_used_bytes: Some(7),
            shared_used_bytes: None,
        })
        .unwrap();
        assert_eq!(json["utilization_percent"], 12.5);
        assert_eq!(json["dedicated_used_bytes"], 7);
        assert!(json["shared_used_bytes"].is_null());
    }
}

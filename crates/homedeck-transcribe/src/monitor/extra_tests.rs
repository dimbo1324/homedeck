use super::*;

#[test]
fn sampling_no_processes_still_reads_the_machine() {
    let mut monitor = ResourceMonitor::new();
    let sample = monitor.sample(&[]);
    assert!(sample.processes.is_empty());
    assert!(sample.logical_cpus >= 1);
    assert!(sample.at_unix_ms > 1_577_836_800_000);
}

#[test]
fn the_first_sample_has_no_rates_for_a_process() {
    let mut monitor = ResourceMonitor::new();
    let first = monitor.sample(&[(0, std::process::id(), ProcessKind::Engine)]);
    assert_eq!(first.processes[0].cpu_percent, None);
}

#[test]
fn a_process_that_does_not_exist_has_neither_cpu_nor_memory() {
    let mut monitor = ResourceMonitor::new();
    let sample = monitor.sample(&[(3, u32::MAX, ProcessKind::Browser)]);
    let load = &sample.processes[0];
    assert_eq!(
        (load.job, load.pid, load.kind),
        (3, u32::MAX, ProcessKind::Browser)
    );
    assert_eq!((load.cpu_percent, load.memory_bytes), (None, None));
}

#[test]
fn processes_come_back_in_the_order_asked_with_their_job_and_kind() {
    let own = std::process::id();
    let asked = [
        (4, own, ProcessKind::Ffmpeg),
        (1, u32::MAX, ProcessKind::Engine),
        (4, own, ProcessKind::Browser),
    ];
    let mut monitor = ResourceMonitor::new();
    let sample = monitor.sample(&asked);
    let got: Vec<_> = sample
        .processes
        .iter()
        .map(|load| (load.job, load.pid, load.kind))
        .collect();
    assert_eq!(got, asked);
    assert!(sample.processes[0].memory_bytes.is_some());
    assert!(sample.processes[2].memory_bytes.is_some());
}

#[test]
fn the_clock_does_not_run_backwards_between_samples() {
    let mut monitor = ResourceMonitor::new();
    let first = monitor.sample(&[]);
    let second = monitor.sample(&[]);
    assert!(second.at_unix_ms >= first.at_unix_ms);
}

#[test]
fn the_default_monitor_works_like_a_new_one() {
    let mut monitor = ResourceMonitor::default();
    assert!(monitor.sample(&[]).logical_cpus >= 1);
}

#[cfg(not(windows))]
#[test]
fn no_gpu_reading_is_reported_where_none_is_read() {
    let mut monitor = ResourceMonitor::new();
    let sample = monitor.sample(&[]);
    assert_eq!((sample.gpu_percent, sample.gpu_memory_bytes), (None, None));
}

#[test]
fn a_sample_serialises_for_the_interface() {
    let mut monitor = ResourceMonitor::new();
    let sample = monitor.sample(&[(0, std::process::id(), ProcessKind::Engine)]);
    let value = serde_json::to_value(&sample).unwrap();
    assert_eq!(value["processes"][0]["kind"], "engine");
    assert!(value["logical_cpus"].as_u64().unwrap() >= 1);
}

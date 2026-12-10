use super::*;

fn secs(value: u64) -> Duration {
    Duration::from_secs(value)
}

#[test]
fn the_eta_is_the_remaining_weight_at_the_pace_so_far() {
    let mut tracker = Tracker::new(&[Some(100.0)]);
    tracker.started(0);
    tracker.progress(0, 50.0);
    assert_eq!(tracker.snapshot(secs(10)).eta_secs, Some(10));
    tracker.progress(0, 25.0);
    assert_eq!(tracker.snapshot(secs(10)).eta_secs, Some(10));
}

#[test]
fn a_slow_start_gets_an_eta_after_twenty_seconds_even_below_five_percent() {
    let mut tracker = Tracker::new(&[Some(100.0)]);
    tracker.started(0);
    tracker.progress(0, 1.0);
    assert_eq!(tracker.snapshot(secs(19)).eta_secs, None);
    assert_eq!(tracker.snapshot(secs(30)).eta_secs, Some(2970));
}

#[test]
fn exactly_five_percent_is_enough_for_an_eta() {
    let mut tracker = Tracker::new(&[Some(100.0)]);
    tracker.started(0);
    tracker.progress(0, 5.0);
    assert!(tracker.snapshot(secs(1)).eta_secs.is_some());
    let mut below = Tracker::new(&[Some(100.0)]);
    below.started(0);
    below.progress(0, 4.9);
    assert_eq!(below.snapshot(secs(1)).eta_secs, None);
}

#[test]
fn out_of_range_and_nonsense_progress_is_clamped_or_ignored() {
    let mut tracker = Tracker::new(&[Some(10.0)]);
    tracker.started(0);
    tracker.progress(0, 250.0);
    assert_eq!(tracker.snapshot(secs(1)).done_percent, 100.0);

    let mut other = Tracker::new(&[Some(10.0)]);
    other.started(0);
    other.progress(0, -40.0);
    assert_eq!(other.snapshot(secs(1)).done_percent, 0.0);
    other.progress(0, f64::NAN);
    assert_eq!(other.snapshot(secs(1)).done_percent, 0.0);
    other.progress(0, 20.0);
    other.progress(0, f64::NAN);
    assert_eq!(other.snapshot(secs(1)).done_percent, 20.0);
}

#[test]
fn a_finished_job_stays_at_one_hundred_percent_whatever_arrives_later() {
    let mut tracker = Tracker::new(&[Some(10.0), Some(10.0)]);
    tracker.started(0);
    tracker.finished(0, JobStatus::Failed);
    tracker.progress(0, 10.0);
    assert_eq!(tracker.snapshot(secs(1)).done_percent, 50.0);
}

#[test]
fn failed_and_cancelled_jobs_are_counted_apart_from_the_done_ones() {
    let mut tracker = Tracker::new(&[Some(1.0); 4]);
    tracker.started(0);
    tracker.finished(0, JobStatus::Done);
    tracker.started(1);
    tracker.finished(1, JobStatus::Failed);
    tracker.finished(2, JobStatus::Cancelled);
    tracker.started(3);
    let overall = tracker.snapshot(secs(5));
    assert_eq!(overall.jobs_total, 4);
    assert_eq!(overall.jobs_done, 1);
    assert_eq!(overall.jobs_failed, 1);
    assert_eq!(overall.jobs_running, 1);
    assert_eq!(overall.done_percent, 75.0);
    assert_eq!(overall.elapsed_secs, 5);
}

#[test]
fn zero_and_negative_durations_weigh_the_average_of_the_known_ones() {
    let mut tracker = Tracker::new(&[Some(100.0), Some(0.0), Some(-5.0), None]);
    tracker.started(1);
    tracker.finished(1, JobStatus::Done);
    assert_eq!(tracker.snapshot(secs(1)).done_percent, 25.0);
}

#[test]
fn a_run_of_unknown_durations_weighs_every_recording_the_same() {
    let mut tracker = Tracker::new(&[None, None, None, None]);
    tracker.started(0);
    tracker.finished(0, JobStatus::Done);
    assert_eq!(tracker.snapshot(secs(1)).done_percent, 25.0);
}

#[test]
fn an_empty_run_is_zero_percent_with_no_eta() {
    let tracker = Tracker::new(&[]);
    let overall = tracker.snapshot(secs(100));
    assert_eq!(overall.jobs_total, 0);
    assert_eq!(overall.eta_secs, None);
}

#[test]
fn the_percent_never_exceeds_one_hundred() {
    let mut tracker = Tracker::new(&[Some(0.1), Some(1e12), None]);
    for job in 0..3 {
        tracker.started(job);
        tracker.progress(job, 100.0);
        tracker.finished(job, JobStatus::Done);
    }
    let overall = tracker.snapshot(secs(1));
    assert!(overall.done_percent <= 100.0);
    assert_eq!(overall.eta_secs, Some(0));
}

#[test]
fn the_throttle_interval_is_a_few_per_second() {
    assert!(OVERALL_INTERVAL >= Duration::from_millis(100));
    assert!(OVERALL_INTERVAL <= Duration::from_secs(1));
}

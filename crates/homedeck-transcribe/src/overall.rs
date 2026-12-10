use std::time::Duration;

use crate::model::{JobStatus, Overall};

const ETA_MIN_PERCENT: f64 = 5.0;
const ETA_MIN_SECS: f64 = 20.0;
pub(crate) const OVERALL_INTERVAL: Duration = Duration::from_millis(250);

#[derive(Clone, Copy, PartialEq, Eq)]
enum State {
    Waiting,
    Running,
    Finished(JobStatus),
}

/// The whole run's progress, weighted by each recording's duration (a recording of
/// unknown length weighs the average of the known ones).
pub(crate) struct Tracker {
    weights: Vec<f64>,
    fractions: Vec<f64>,
    states: Vec<State>,
}

impl Tracker {
    pub(crate) fn new(durations: &[Option<f64>]) -> Self {
        let known: Vec<f64> = durations
            .iter()
            .flatten()
            .copied()
            .filter(|duration| *duration > 0.0)
            .collect();
        let average = if known.is_empty() {
            1.0
        } else {
            known.iter().sum::<f64>() / known.len() as f64
        };
        let weights = durations
            .iter()
            .map(|duration| {
                duration
                    .filter(|duration| *duration > 0.0)
                    .unwrap_or(average)
            })
            .collect::<Vec<_>>();
        Self {
            fractions: vec![0.0; weights.len()],
            states: vec![State::Waiting; weights.len()],
            weights,
        }
    }

    pub(crate) fn started(&mut self, job: usize) {
        self.states[job] = State::Running;
    }

    pub(crate) fn progress(&mut self, job: usize, percent: f64) {
        let fraction = (percent / 100.0).clamp(0.0, 1.0);
        if fraction > self.fractions[job] {
            self.fractions[job] = fraction;
        }
    }

    pub(crate) fn finished(&mut self, job: usize, status: JobStatus) {
        self.states[job] = State::Finished(status);
        self.fractions[job] = 1.0;
    }

    pub(crate) fn snapshot(&self, elapsed: Duration) -> Overall {
        let total: f64 = self.weights.iter().sum();
        let done: f64 = self
            .weights
            .iter()
            .zip(&self.fractions)
            .map(|(weight, fraction)| weight * fraction)
            .sum();
        let percent = if total > 0.0 {
            done / total * 100.0
        } else {
            0.0
        };
        let elapsed_secs = elapsed.as_secs_f64();
        let eta_secs = (done > 0.0 && (percent >= ETA_MIN_PERCENT || elapsed_secs >= ETA_MIN_SECS))
            .then(|| ((total - done) / (done / elapsed_secs)).max(0.0).round() as u64);
        let count = |wanted: fn(State) -> bool| self.states.iter().filter(|s| wanted(**s)).count();
        Overall {
            done_percent: percent as f32,
            elapsed_secs: elapsed.as_secs(),
            eta_secs,
            jobs_total: self.states.len(),
            jobs_done: count(|state| state == State::Finished(JobStatus::Done)),
            jobs_failed: count(|state| state == State::Finished(JobStatus::Failed)),
            jobs_running: count(|state| state == State::Running),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percent_is_weighted_by_duration() {
        let mut tracker = Tracker::new(&[Some(100.0), Some(300.0)]);
        tracker.started(0);
        tracker.finished(0, JobStatus::Done);
        let overall = tracker.snapshot(Duration::from_secs(10));
        assert_eq!(overall.done_percent, 25.0);
        tracker.started(1);
        tracker.progress(1, 50.0);
        assert_eq!(tracker.snapshot(Duration::from_secs(10)).done_percent, 62.5);
    }

    #[test]
    fn unknown_durations_weigh_the_average() {
        let mut tracker = Tracker::new(&[Some(100.0), None, Some(300.0)]);
        tracker.finished(1, JobStatus::Done);
        let percent = tracker.snapshot(Duration::ZERO).done_percent;
        assert!((percent - 200.0 / 600.0 * 100.0).abs() < 1e-3);
        let mut blind = Tracker::new(&[None, None]);
        blind.finished(0, JobStatus::Failed);
        assert_eq!(blind.snapshot(Duration::ZERO).done_percent, 50.0);
    }

    #[test]
    fn progress_never_goes_backwards() {
        let mut tracker = Tracker::new(&[Some(10.0)]);
        tracker.progress(0, 60.0);
        tracker.progress(0, 30.0);
        assert_eq!(tracker.snapshot(Duration::ZERO).done_percent, 60.0);
    }

    #[test]
    fn eta_waits_for_five_percent_or_twenty_seconds() {
        let mut tracker = Tracker::new(&[Some(100.0)]);
        tracker.progress(0, 2.0);
        assert_eq!(tracker.snapshot(Duration::from_secs(10)).eta_secs, None);
        assert_eq!(
            tracker.snapshot(Duration::from_secs(20)).eta_secs,
            Some(980)
        );
        tracker.progress(0, 10.0);
        assert_eq!(tracker.snapshot(Duration::from_secs(10)).eta_secs, Some(90));
    }

    #[test]
    fn no_eta_without_any_progress() {
        let tracker = Tracker::new(&[Some(100.0)]);
        assert_eq!(tracker.snapshot(Duration::from_secs(100)).eta_secs, None);
    }

    #[test]
    fn counts_follow_the_states() {
        let mut tracker = Tracker::new(&[Some(1.0); 4]);
        tracker.finished(0, JobStatus::Done);
        tracker.finished(1, JobStatus::Failed);
        tracker.started(2);
        let overall = tracker.snapshot(Duration::from_secs(3));
        assert_eq!(
            (
                overall.jobs_total,
                overall.jobs_done,
                overall.jobs_failed,
                overall.jobs_running
            ),
            (4, 1, 1, 1)
        );
        assert_eq!(overall.elapsed_secs, 3);
    }

    #[test]
    fn a_finished_run_is_one_hundred_percent_with_no_time_left() {
        let mut tracker = Tracker::new(&[Some(10.0), Some(10.0)]);
        tracker.finished(0, JobStatus::Done);
        tracker.finished(1, JobStatus::Cancelled);
        let overall = tracker.snapshot(Duration::from_secs(30));
        assert_eq!(overall.done_percent, 100.0);
        assert_eq!(overall.eta_secs, Some(0));
    }
}

#[cfg(test)]
mod extra_tests;

use std::sync::Mutex;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use crate::engine::truncate_message;
use crate::model::{JobResult, LogLevel, ProcessKind, Stage, TranscribeEvent};
use crate::overall::{OVERALL_INTERVAL, Tracker};

struct State {
    tracker: Tracker,
    last_overall: Option<Instant>,
}

/// Every event of a run goes out through here, one at a time and in the order it
/// happened, whichever worker thread it came from.
pub(crate) struct Reporter<'a> {
    on_event: &'a (dyn Fn(TranscribeEvent) + Sync),
    started: Instant,
    state: Mutex<State>,
}

impl<'a> Reporter<'a> {
    pub(crate) fn new(
        on_event: &'a (dyn Fn(TranscribeEvent) + Sync),
        durations: &[Option<f64>],
    ) -> Self {
        Self {
            on_event,
            started: Instant::now(),
            state: Mutex::new(State {
                tracker: Tracker::new(durations),
                last_overall: None,
            }),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    pub(crate) fn emit(&self, event: TranscribeEvent) {
        let _guard = self.lock();
        (self.on_event)(event);
    }

    pub(crate) fn job_started(&self, job: usize) {
        self.lock().tracker.started(job);
    }

    pub(crate) fn stage(
        &self,
        job: usize,
        stage: Stage,
        pid: Option<u32>,
        process: Option<ProcessKind>,
    ) {
        self.emit(TranscribeEvent::Stage {
            job,
            stage,
            pid,
            process,
        });
    }

    pub(crate) fn progress(&self, job: usize, percent: f32, processed_secs: Option<f64>) {
        let mut state = self.lock();
        state.tracker.progress(job, f64::from(percent));
        (self.on_event)(TranscribeEvent::Progress {
            job,
            percent,
            processed_secs,
        });
        let now = Instant::now();
        let due = state
            .last_overall
            .is_none_or(|last| now.duration_since(last) >= OVERALL_INTERVAL);
        if due {
            state.last_overall = Some(now);
            let overall = state.tracker.snapshot(self.started.elapsed());
            (self.on_event)(TranscribeEvent::Overall { overall });
        }
    }

    pub(crate) fn log(&self, job: Option<usize>, level: LogLevel, message: &str) {
        self.emit(TranscribeEvent::Log {
            job,
            level,
            at_unix_ms: unix_millis(),
            message: truncate_message(message),
        });
    }

    pub(crate) fn job_finished(&self, result: JobResult) {
        let mut state = self.lock();
        state.tracker.finished(result.job, result.status);
        (self.on_event)(TranscribeEvent::JobFinished { result });
        self.overall_now(&mut state);
    }

    pub(crate) fn finish(&self) {
        let mut state = self.lock();
        self.overall_now(&mut state);
    }

    fn overall_now(&self, state: &mut State) {
        state.last_overall = Some(Instant::now());
        let overall = state.tracker.snapshot(self.started.elapsed());
        (self.on_event)(TranscribeEvent::Overall { overall });
    }
}

pub(crate) fn unix_millis() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| {
            i64::try_from(elapsed.as_millis()).unwrap_or(i64::MAX)
        })
}

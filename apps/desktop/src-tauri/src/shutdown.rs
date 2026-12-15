//! What has to happen before the application goes away, however it is asked to.
//!
//! Three paths lead out and each calls [`release`]: the window being destroyed, the tray's
//! Quit, and Tauri's final `RunEvent::Exit`. Closing the window only destroys it when there
//! is no tray to hide it into; otherwise the process stays up and only a Quit reaches this.
//! More than one of them fires on an ordinary exit, so everything here is safe to repeat.

use std::time::{Duration, Instant};

use crate::state::{AppState, TranscribeActivity};

/// How long an exit waits for a cancelled transcription, comparison or update to stop.
/// Their engine processes are ended by the run's own thread, which dies with this process:
/// leaving without waiting would orphan a busy engine and its work folder.
const TRANSCRIBE_STOP_LIMIT: Duration = Duration::from_secs(5);

/// How long an exit waits for a cancelled answer of the assistant to stop.
pub const ASSISTANT_STOP_LIMIT: Duration = Duration::from_secs(3);

/// How long an exit waits for the search indexer to finish the transaction it is in.
pub const INDEXER_STOP_LIMIT: Duration = Duration::from_secs(5);

/// How long an exit waits for the collector to flush its buffers and release the archive.
pub const COLLECTOR_STOP_LIMIT: Duration = Duration::from_secs(5);

/// Stops background work and undoes every pause homedeck placed on another process.
pub fn release(state: &AppState) {
    // A background export holding a half-built staging directory must be told to stop,
    // or it would keep writing into a directory nobody is going to look at. The
    // pipeline's own cleanup then removes it.
    state.runs.cancel_all();
    state.watch.clear();
    // Cancelled just above with every run; the answer's thread saves what it has and ends.
    wait_until(|| !state.assistant.is_busy(), ASSISTANT_STOP_LIMIT);
    // The index is a cache, so a pass that does not end in time loses nothing: the next
    // start goes on from the last committed step.
    let _stopped = state.knowledge.stop(INDEXER_STOP_LIMIT);
    // The collector must flush its live buffers and release the archive lock before the
    // process dies; a half-written part would otherwise be all a later run sees.
    state.telegram.stop(COLLECTOR_STOP_LIMIT);
    // Failures are in the activity log; there is no window left to show them in, and a
    // later call tries them again.
    let _still_suspended = state.processes.resume_all_suspended();
    // Past the limit the exit goes ahead regardless; a run folder left behind is swept by
    // a later run.
    let _stopped = wait_until_idle(&state.transcribe, TRANSCRIBE_STOP_LIMIT);
}

/// Polls `done` until it holds or `limit` passes; `true` when it held.
fn wait_until(done: impl Fn() -> bool, limit: Duration) -> bool {
    let until = Instant::now() + limit;
    loop {
        if done() {
            return true;
        }
        if Instant::now() >= until {
            return false;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
}

/// `true` once nothing holds the Transcription module, `false` if `limit` passed first.
fn wait_until_idle(activity: &TranscribeActivity, limit: Duration) -> bool {
    let until = Instant::now() + limit;
    loop {
        if activity.current().is_none() {
            return true;
        }
        if Instant::now() >= until {
            return false;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::state::TranscribeActivityKind;

    #[test]
    fn an_idle_module_does_not_hold_up_an_exit() {
        let activity = TranscribeActivity::default();
        let started = Instant::now();
        assert!(wait_until_idle(&activity, Duration::from_secs(5)));
        assert!(started.elapsed() < Duration::from_secs(1));
    }

    #[test]
    fn an_exit_waits_for_a_run_that_is_stopping() {
        let activity = Arc::new(TranscribeActivity::default());
        assert!(activity.begin("run-1", TranscribeActivityKind::Transcription));
        let stopping = Arc::clone(&activity);
        let worker = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(150));
            stopping.end("run-1");
        });
        assert!(wait_until_idle(&activity, Duration::from_secs(10)));
        assert!(activity.current().is_none());
        worker.join().unwrap();
    }

    #[test]
    fn an_exit_goes_ahead_when_a_run_does_not_stop_in_time() {
        let activity = TranscribeActivity::default();
        assert!(activity.begin("run-1", TranscribeActivityKind::Transcription));
        let started = Instant::now();
        assert!(!wait_until_idle(&activity, Duration::from_millis(100)));
        assert!(started.elapsed() >= Duration::from_millis(100));
    }
}

//! Process-wide state: the running background work, the watcher, and what module
//! "System" has to remember.
//!
//! An export runs on a background thread for as long as it takes, while the UI stays
//! live. That means two things must be reachable from a later command: the token that
//! cancels the run, and the staging directory it is building. Both live here, keyed by
//! the run id the frontend was handed when it started the export.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use homedeck_core::CancellationToken;

use crate::commands::assistant::AssistantActivity;
use crate::commands::knowledge::KnowledgeHost;
use crate::commands::process::ProcessControl;
use crate::commands::system::sampling::SystemSampler;
use crate::commands::telegram::host::TelegramHost;

/// Locks `mutex`, taking the data back even if a previous holder panicked.
///
/// Every lock here used to be `.expect("… is never poisoned")`. That message asserted an
/// invariant nobody had proved: a mutex is poisoned when a thread panics *while holding
/// it*, and the code inside these sections touches a `HashMap` and a
/// `Box<dyn Any + Send>` — nothing that cannot panic in principle. One such panic would
/// have made every later `lock()` return `Err`, so the `expect` would fire
/// unconditionally from then on and the run registry would be dead for the rest of the
/// process: no starting an export, no cancelling one, no closing the window cleanly.
/// The user's only cure would be restarting the app, with no clue why.
///
/// Ignoring the poison is right *for this data specifically*, and that is the argument
/// `.ai/project/12-domain-rules.md` asks for rather than an assertion. What these
/// mutexes guard is a lookup table of live runs and one optional watcher handle. A panic
/// elsewhere cannot leave either in a state that is *wrong* — only, at worst, missing an
/// insert or a removal that the panicking operation was about to make. A stale entry is
/// already an ordinary case the registry handles (`cancel` on a finished run is
/// documented as harmless), so recovering and carrying on is strictly better than
/// bringing down every subsequent export.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// A single in-flight export.
struct ActiveRun {
    cancel: CancellationToken,
}

/// The registry of in-flight exports.
///
/// Keyed by a string id rather than an integer because the frontend receives it before
/// the database has assigned an `export_run.id` — the run does not exist in history
/// until it finishes, but it must be cancellable from the moment it starts.
#[derive(Default)]
pub struct RunRegistry {
    runs: Mutex<HashMap<String, ActiveRun>>,
    next_id: Mutex<u64>,
}

impl RunRegistry {
    /// Registers a new run and returns `(run_id, cancel_token)`.
    pub fn start(&self) -> (String, CancellationToken) {
        let cancel = CancellationToken::new();
        let run_id = {
            // A monotonic counter, not a timestamp: two exports started inside the same
            // second must not collide, and the id is never shown to the user.
            let mut next = lock(&self.next_id);
            *next += 1;
            format!("run-{next}")
        };
        lock(&self.runs).insert(
            run_id.clone(),
            ActiveRun {
                cancel: cancel.clone(),
            },
        );
        (run_id, cancel)
    }

    /// Cancels `run_id` if it is still running. A missing id is not an error: the run
    /// may have finished between the user pressing the button and this arriving.
    pub fn cancel(&self, run_id: &str) {
        if let Some(run) = lock(&self.runs).get(run_id) {
            run.cancel.cancel();
        }
    }

    /// Removes a finished run. Called on every exit path, including the error one.
    pub fn finish(&self, run_id: &str) {
        lock(&self.runs).remove(run_id);
    }

    pub fn is_running(&self, run_id: &str) -> bool {
        lock(&self.runs).contains_key(run_id)
    }

    /// Cancels every in-flight run. Used when the window closes: a background export
    /// holding a half-built staging directory must be told to stop, not left orphaned.
    pub fn cancel_all(&self) {
        for run in lock(&self.runs).values() {
            run.cancel.cancel();
        }
    }

    /// Registers work that lasts as long as one command call, so that closing the window
    /// cancels it too. It is removed when the returned value is dropped.
    pub fn scoped(self: &Arc<Self>) -> ScopedRun {
        let (id, cancel) = self.start();
        ScopedRun {
            registry: Arc::clone(self),
            id,
            cancel,
        }
    }
}

/// A [`RunRegistry`] entry owned by the call that does the work.
pub struct ScopedRun {
    registry: Arc<RunRegistry>,
    id: String,
    cancel: CancellationToken,
}

impl ScopedRun {
    pub fn cancel_token(&self) -> &CancellationToken {
        &self.cancel
    }
}

impl Drop for ScopedRun {
    fn drop(&mut self) {
        self.registry.finish(&self.id);
    }
}

/// The active filesystem watcher, if watch mode is on.
///
/// Holds the `notify` watcher alive — dropping it stops the watch, which is exactly what
/// `stop_watch` needs and what must also happen if a second `start_watch` arrives for a
/// different project.
#[derive(Default)]
pub struct WatchState {
    watcher: Mutex<Option<Box<dyn std::any::Any + Send>>>,
    /// Moved on by every start and stop; read and written only with `watcher` locked.
    latest: AtomicU64,
}

/// A start that is still under way, from [`WatchState::begin`].
#[derive(Debug, Clone, Copy)]
pub struct WatchTicket(u64);

impl WatchState {
    /// Installs `watcher`, dropping any previous one.
    pub fn replace(&self, watcher: Box<dyn std::any::Any + Send>) {
        *lock(&self.watcher) = Some(watcher);
    }

    /// Announces a start. Setting a watch up walks the project, off the thread that
    /// receives stop requests, so the result has to be offered back through
    /// [`Self::install`].
    pub fn begin(&self) -> WatchTicket {
        let _guard = lock(&self.watcher);
        WatchTicket(self.latest.fetch_add(1, Ordering::SeqCst) + 1)
    }

    /// Installs `watcher` unless something was started or stopped after `ticket` was
    /// issued, in which case it is dropped, which ends it.
    pub fn install(&self, ticket: WatchTicket, watcher: Box<dyn std::any::Any + Send>) -> bool {
        let mut slot = lock(&self.watcher);
        if self.latest.load(Ordering::SeqCst) != ticket.0 {
            drop(slot);
            drop(watcher);
            return false;
        }
        *slot = Some(watcher);
        true
    }

    pub fn clear(&self) {
        let mut slot = lock(&self.watcher);
        self.latest.fetch_add(1, Ordering::SeqCst);
        *slot = None;
    }

    pub fn is_watching(&self) -> bool {
        lock(&self.watcher).is_some()
    }
}

/// Everything a command may reach for, installed once at startup with `app.manage`.
/// What module "Transcription" is doing. One thing at a time: a run and a comparison
/// compete for the same engine and memory, and an update replaces files a run would be
/// reading.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TranscribeActivityKind {
    Transcription,
    Comparison,
    Update,
}

#[derive(Default)]
pub struct TranscribeActivity {
    current: Mutex<Option<(String, TranscribeActivityKind)>>,
    last_check: Mutex<Option<(std::path::PathBuf, homedeck_transcribe_updates::UpdateCheck)>>,
}

impl TranscribeActivity {
    /// Claims the module for `run_id`; `false` when something else holds it.
    pub fn begin(&self, run_id: &str, kind: TranscribeActivityKind) -> bool {
        let mut current = lock(&self.current);
        if current.is_some() {
            return false;
        }
        *current = Some((run_id.to_string(), kind));
        true
    }

    /// Releases the module if `run_id` holds it.
    pub fn end(&self, run_id: &str) {
        let mut current = lock(&self.current);
        if current.as_ref().is_some_and(|(id, _)| id == run_id) {
            *current = None;
        }
    }

    pub fn current(&self) -> Option<TranscribeActivityKind> {
        lock(&self.current).as_ref().map(|(_, kind)| *kind)
    }

    /// Keeps the update check this process made for a tools folder, so an update can
    /// only install what that check found — versions, revisions and SHA-256 values the
    /// webview hands back are compared, never trusted.
    pub fn remember_check(
        &self,
        tools_root: &std::path::Path,
        check: &homedeck_transcribe_updates::UpdateCheck,
    ) {
        *lock(&self.last_check) = Some((tools_root.to_path_buf(), check.clone()));
    }

    pub fn is_last_check(
        &self,
        tools_root: &std::path::Path,
        check: &homedeck_transcribe_updates::UpdateCheck,
    ) -> bool {
        lock(&self.last_check)
            .as_ref()
            .is_some_and(|(root, last)| root == tools_root && last == check)
    }
}

#[derive(Default)]
pub struct AppState {
    pub transcribe: Arc<TranscribeActivity>,
    pub runs: Arc<RunRegistry>,
    pub watch: Arc<WatchState>,
    pub sampler: Arc<SystemSampler>,
    pub processes: Arc<ProcessControl>,
    pub knowledge: Arc<KnowledgeHost>,
    /// The one running Telegram collector (Q69). Collection is off until the settings say
    /// otherwise and the account is signed in.
    pub telegram: Arc<TelegramHost>,
    /// The assistant's one answer in progress, if any.
    pub assistant: Arc<AssistantActivity>,
    /// Set once the tray icon exists: only then may closing the window hide it
    /// ([`crate::tray::close_action`]).
    pub tray_active: AtomicBool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_run_gets_a_distinct_id() {
        let registry = RunRegistry::default();
        let (first, _) = registry.start();
        let (second, _) = registry.start();
        assert_ne!(first, second);
    }

    #[test]
    fn cancelling_a_run_trips_the_token_the_export_thread_is_holding() {
        let registry = RunRegistry::default();
        let (run_id, token) = registry.start();
        assert!(!token.is_cancelled());

        registry.cancel(&run_id);
        assert!(token.is_cancelled());
    }

    #[test]
    fn cancelling_an_unknown_run_is_not_an_error() {
        // The user can press cancel in the instant a run finishes; that race must be
        // harmless rather than a visible failure.
        let registry = RunRegistry::default();
        registry.cancel("run-does-not-exist");
    }

    #[test]
    fn a_finished_run_is_no_longer_cancellable_and_leaves_no_entry() {
        let registry = RunRegistry::default();
        let (run_id, token) = registry.start();
        assert!(registry.is_running(&run_id));

        registry.finish(&run_id);
        assert!(!registry.is_running(&run_id));

        // Cancelling after the fact must not reach the (now detached) token.
        registry.cancel(&run_id);
        assert!(!token.is_cancelled());
    }

    #[test]
    fn cancel_all_stops_every_in_flight_run() {
        // What window-close does: no background export may be left building a staging
        // directory nobody will clean up.
        let registry = RunRegistry::default();
        let (_, first) = registry.start();
        let (_, second) = registry.start();

        registry.cancel_all();

        assert!(first.is_cancelled());
        assert!(second.is_cancelled());
    }

    #[test]
    fn the_registry_still_works_after_a_thread_panics_holding_the_lock() {
        // The defect this replaced: with `.expect("never poisoned")`, one panic inside
        // any critical section killed the registry for the whole process — every later
        // start/cancel/close panicked too, and the user's only cure was restarting the
        // app. Poisoning it deliberately here is the only way to prove the recovery is
        // real rather than asserted.
        let registry = Arc::new(RunRegistry::default());
        let (existing_id, existing_token) = registry.start();

        let poisoner = Arc::clone(&registry);
        let result = std::thread::spawn(move || {
            let _guard = lock(&poisoner.runs);
            panic!("simulated panic while holding the registry lock");
        })
        .join();
        assert!(
            result.is_err(),
            "the helper thread must actually have panicked"
        );

        // Everything the app needs must still work.
        assert!(registry.is_running(&existing_id));
        let (new_id, new_token) = registry.start();
        assert_ne!(new_id, existing_id);

        registry.cancel_all();
        assert!(existing_token.is_cancelled());
        assert!(new_token.is_cancelled());

        registry.finish(&existing_id);
        assert!(!registry.is_running(&existing_id));
    }

    #[test]
    fn the_watch_state_still_works_after_a_thread_panics_holding_the_lock() {
        let state = Arc::new(WatchState::default());
        state.replace(Box::new(()));

        let poisoner = Arc::clone(&state);
        let result = std::thread::spawn(move || {
            let _guard = lock(&poisoner.watcher);
            panic!("simulated panic while holding the watch lock");
        })
        .join();
        assert!(result.is_err());

        assert!(state.is_watching());
        state.clear();
        assert!(!state.is_watching());
    }

    #[test]
    fn a_scoped_run_is_cancelled_with_the_rest_and_removed_when_dropped() {
        let registry = Arc::new(RunRegistry::default());
        let scoped = registry.scoped();
        let id = scoped.id.clone();
        let token = scoped.cancel_token().clone();
        assert!(registry.is_running(&id));
        assert!(!token.is_cancelled());

        registry.cancel_all();
        assert!(token.is_cancelled());

        drop(scoped);
        assert!(!registry.is_running(&id));
    }

    #[test]
    fn a_watch_set_up_after_it_was_stopped_or_superseded_is_discarded() {
        let state = WatchState::default();

        let stopped = state.begin();
        state.clear();
        assert!(!state.install(stopped, Box::new(())));
        assert!(!state.is_watching(), "a stop must win over a slower start");

        let older = state.begin();
        let newer = state.begin();
        let dropped = Arc::new(());
        assert!(state.install(newer, Box::new(())));
        assert!(!state.install(older, Box::new(Arc::clone(&dropped))));
        assert_eq!(Arc::strong_count(&dropped), 1, "the stale watcher is ended");
        assert!(state.is_watching());
    }

    #[test]
    fn replacing_a_watcher_drops_the_previous_one() {
        // Switching projects must not leave the old project still being watched.
        let state = WatchState::default();
        assert!(!state.is_watching());

        state.replace(Box::new(()));
        assert!(state.is_watching());

        state.replace(Box::new(()));
        assert!(state.is_watching());

        state.clear();
        assert!(!state.is_watching());
    }
}

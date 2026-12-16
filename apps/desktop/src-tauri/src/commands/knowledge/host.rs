//! The one thread that keeps the search index of the archive in use up to date.
//!
//! It starts the first time a command needs the index and stops in
//! [`crate::shutdown::release`] after the transaction it is in. Every pass opens the index's
//! single writer and lets it go again, so the command line can index the same archive
//! between two passes; readers open connections of their own and never wait for this thread.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use homedeck_chats::UtcSeconds;
use homedeck_core::CancellationToken;
use homedeck_knowledge::KnowledgeError;
use homedeck_knowledge::index::{IndexBuilder, IndexReader, IndexWriter, Progress};
use homedeck_knowledge::packs::mounted_sources;
use homedeck_knowledge::topics::TopicSet;

use crate::dto::{KnowledgeIndexState, KnowledgeIndexStatus};
use crate::error::code;

/// How often the archive is looked at again, as the guide's `search.interval_seconds`.
pub const PASS_INTERVAL: Duration = Duration::from_secs(5);
const EVENT_GAP: Duration = Duration::from_millis(150);

pub type EmitIndex = Arc<dyn Fn(KnowledgeIndexStatus) + Send + Sync>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    pub root: PathBuf,
    pub index: PathBuf,
}

enum Message {
    Point(Target),
    Rebuild,
    Stop,
}

struct Worker {
    sender: Sender<Message>,
    handle: JoinHandle<()>,
    cancel: CancellationToken,
    target: Target,
    /// Goes up with every new target, which ends a pass over the old one.
    turn: Arc<AtomicU64>,
}

pub struct KnowledgeHost {
    interval: Duration,
    worker: Mutex<Option<Worker>>,
    status: Arc<Mutex<KnowledgeIndexStatus>>,
}

fn idle() -> KnowledgeIndexStatus {
    KnowledgeIndexStatus {
        state: KnowledgeIndexState::Idle,
        indexed: 0,
        total: 0,
        postponed: 0,
        error_code: None,
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

impl Default for KnowledgeHost {
    fn default() -> Self {
        Self::with_interval(PASS_INTERVAL)
    }
}

impl KnowledgeHost {
    pub fn with_interval(interval: Duration) -> Self {
        Self {
            interval,
            worker: Mutex::new(None),
            status: Arc::new(Mutex::new(idle())),
        }
    }

    pub fn status(&self) -> KnowledgeIndexStatus {
        lock(&self.status).clone()
    }

    pub fn is_running(&self) -> bool {
        lock(&self.worker).is_some()
    }

    /// Makes the thread work on `target`, starting it if it is not running. The same target
    /// again changes nothing.
    pub fn point_at(&self, target: Target, emit: EmitIndex) {
        let mut slot = lock(&self.worker);
        if let Some(worker) = slot.as_mut() {
            if worker.target == target {
                return;
            }
            *lock(&self.status) = initial_status(&target);
            worker.target = target.clone();
            worker.turn.fetch_add(1, Ordering::SeqCst);
            if worker.sender.send(Message::Point(target.clone())).is_ok() {
                return;
            }
        }
        *lock(&self.status) = initial_status(&target);
        let (sender, receiver) = channel();
        let cancel = CancellationToken::new();
        let turn = Arc::new(AtomicU64::new(0));
        let thread = Thread {
            receiver,
            cancel: cancel.clone(),
            status: Arc::clone(&self.status),
            emit,
            interval: self.interval,
            target: Some(target.clone()),
            rebuild: false,
            turn: Arc::clone(&turn),
        };
        match std::thread::Builder::new()
            .name("knowledge-indexer".to_string())
            .spawn(move || thread.run())
        {
            Ok(handle) => {
                *slot = Some(Worker {
                    sender,
                    handle,
                    cancel,
                    target,
                    turn,
                });
            }
            Err(_) => {
                *lock(&self.status) = KnowledgeIndexStatus {
                    error_code: Some(code::INDEX_UNAVAILABLE.to_string()),
                    state: KnowledgeIndexState::Error,
                    ..idle()
                };
            }
        }
    }

    /// Builds the index again from the archive. `false` when no thread is running.
    pub fn rebuild(&self) -> bool {
        lock(&self.worker)
            .as_ref()
            .is_some_and(|worker| worker.sender.send(Message::Rebuild).is_ok())
    }

    /// Stops the thread after its current transaction. `true` once it has ended, `false` if
    /// `limit` passed first and it was left to finish on its own.
    pub fn stop(&self, limit: Duration) -> bool {
        let Some(worker) = lock(&self.worker).take() else {
            return true;
        };
        worker.cancel.cancel();
        let _ = worker.sender.send(Message::Stop);
        let until = Instant::now() + limit;
        while !worker.handle.is_finished() {
            if Instant::now() >= until {
                return false;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        let _ = worker.handle.join();
        true
    }
}

fn initial_status(target: &Target) -> KnowledgeIndexStatus {
    let known = IndexReader::open(&target.index).and_then(|reader| reader.status());
    match known {
        Ok(status) => KnowledgeIndexStatus {
            state: if status.ready {
                KnowledgeIndexState::Ready
            } else {
                KnowledgeIndexState::Building
            },
            indexed: status.indexed,
            total: status.total,
            postponed: 0,
            error_code: None,
        },
        Err(_) => KnowledgeIndexStatus {
            state: KnowledgeIndexState::Building,
            ..idle()
        },
    }
}

struct Thread {
    receiver: std::sync::mpsc::Receiver<Message>,
    cancel: CancellationToken,
    status: Arc<Mutex<KnowledgeIndexStatus>>,
    emit: EmitIndex,
    interval: Duration,
    target: Option<Target>,
    rebuild: bool,
    turn: Arc<AtomicU64>,
}

impl Thread {
    fn run(mut self) {
        let mut run_now = true;
        loop {
            let wait = if run_now {
                Duration::ZERO
            } else {
                self.interval
            };
            run_now = match self.receiver.recv_timeout(wait) {
                Ok(Message::Stop) | Err(RecvTimeoutError::Disconnected) => return,
                Ok(Message::Point(target)) => {
                    self.target = Some(target);
                    true
                }
                Ok(Message::Rebuild) => {
                    self.rebuild = true;
                    true
                }
                Err(RecvTimeoutError::Timeout) => {
                    if self.cancel.is_cancelled() {
                        return;
                    }
                    let outcome = catch_unwind(AssertUnwindSafe(|| self.pass()));
                    if outcome.is_err() {
                        self.publish(error_status(), true);
                    }
                    false
                }
            };
        }
    }

    fn pass(&mut self) {
        let Some(target) = self.target.clone() else {
            return;
        };
        let turn = self.turn.load(Ordering::SeqCst);
        let rebuild = std::mem::take(&mut self.rebuild);
        let opened = if rebuild {
            IndexWriter::create(&target.index, &target.root)
        } else {
            IndexWriter::open(&target.index, &target.root)
        };
        let mut writer = match opened {
            Ok(writer) => writer,
            Err(KnowledgeError::Busy) => {
                self.rebuild |= rebuild;
                return;
            }
            Err(_) => {
                self.publish(error_status(), true);
                return;
            }
        };
        let stays_usable = !rebuild
            && matches!(
                lock(&self.status).state,
                KnowledgeIndexState::Ready | KnowledgeIndexState::Partial
            );
        if rebuild {
            self.publish(
                KnowledgeIndexStatus {
                    state: KnowledgeIndexState::Building,
                    ..idle()
                },
                true,
            );
        }
        let this_pass = CancellationToken::new();
        if let Ok(paths) = homedeck_core::AppPaths::resolve()
            && let Ok(topics) = TopicSet::load(paths.settings_dir())
            && writer.set_topics(topics, &this_pass).is_err()
        {
            self.publish(error_status(), true);
            return;
        }
        let now = UtcSeconds(homedeck_core::time::unix_timestamp_now());
        let mut last_sent = Instant::now() - EVENT_GAP;
        let status = Arc::clone(&self.status);
        let emit = Arc::clone(&self.emit);
        let outcome =
            IndexBuilder::new(&mut writer, &target.root).run_pass(now, &this_pass, |progress| {
                let outdated = self.turn.load(Ordering::SeqCst) != turn;
                if outdated || self.cancel.is_cancelled() {
                    this_pass.cancel();
                }
                if outdated {
                    return;
                }
                let mut next = status_of(progress);
                if stays_usable && next.state == KnowledgeIndexState::Building {
                    next.state = KnowledgeIndexState::Ready;
                }
                let finished = !progress.more;
                let changed = {
                    let mut current = lock(&status);
                    let changed = *current != next;
                    *current = next.clone();
                    changed
                };
                if changed && (finished || last_sent.elapsed() >= EVENT_GAP) {
                    last_sent = Instant::now();
                    emit(next);
                }
            });
        if outcome.is_err() {
            self.publish(error_status(), true);
            return;
        }
        refresh_mounted_packs(now, &this_pass);
    }

    fn publish(&self, next: KnowledgeIndexStatus, force: bool) {
        let changed = {
            let mut current = lock(&self.status);
            let changed = *current != next;
            *current = next.clone();
            changed
        };
        if changed || force {
            (self.emit)(next);
        }
    }
}

/// Brings the indexes of the mounted packs up to date after a pass over the live archive, so
/// that a search only reads them. A pack that cannot be indexed is left out of the search.
fn refresh_mounted_packs(now: UtcSeconds, cancel: &CancellationToken) {
    if let Ok(paths) = homedeck_core::AppPaths::resolve() {
        let _ = mounted_sources(paths.settings_dir(), paths.data_dir(), now, cancel);
    }
}

fn error_status() -> KnowledgeIndexStatus {
    KnowledgeIndexStatus {
        state: KnowledgeIndexState::Error,
        error_code: Some(code::INDEX_UNAVAILABLE.to_string()),
        ..idle()
    }
}

fn status_of(progress: Progress) -> KnowledgeIndexStatus {
    let state = match (progress.more, progress.ready, progress.postponed) {
        (true, _, _) => KnowledgeIndexState::Building,
        (false, true, _) => KnowledgeIndexState::Ready,
        (false, false, 0) => KnowledgeIndexState::Building,
        (false, false, _) => KnowledgeIndexState::Partial,
    };
    KnowledgeIndexStatus {
        state,
        indexed: progress.indexed,
        total: progress.total,
        postponed: progress.postponed as u64,
        error_code: None,
    }
}

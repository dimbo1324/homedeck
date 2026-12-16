//! The worker of one chat: recover or head backfill, catch-up, live batches, the background
//! tail backfill, reconcile and recheck. `state.json` is the truth; every change to it or to
//! the files happens under the chat's lock and starts with a fresh load.

pub(crate) mod buffer;
mod catch_up;
mod head;
mod live;
pub(crate) mod signals;
pub(crate) mod store;
mod tail;
mod view;

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use homedeck_chats::UtcSeconds;
use homedeck_chats::state::{ChatState, Phase};
use tokio::sync::{Mutex, mpsc, watch};

use crate::backoff::CHAT_RETRY;
use crate::env::Env;
use crate::error::GatewayError;
use crate::events::Level;
use crate::gateway::{ChatEvent, TelegramGateway};
use crate::halt::{Halt, HaltResult};
use crate::worker::buffer::{LiveBuffer, RecentIds};
use crate::worker::signals::Signals;
use crate::worker::store::WorkerStore;
use crate::worker::tail::TailSlot;

pub(crate) const STOP_GRACE: Duration = Duration::from_secs(5);
pub(crate) const LONG_FLOOD_SECONDS: u32 = 600;

#[derive(Debug, Clone)]
pub(crate) struct TrackedChat {
    pub chat_id: i64,
    pub title: String,
    pub username: Option<String>,
    pub folder_name: String,
}

pub(crate) struct ChatWorker<G> {
    pub(crate) env: Rc<Env<G>>,
    pub(crate) chat: TrackedChat,
    pub(crate) store: WorkerStore,
    pub(crate) lock: Mutex<()>,
    pub(crate) signals: Signals,
    sender: mpsc::UnboundedSender<ChatEvent>,
    receiver: Mutex<mpsc::UnboundedReceiver<ChatEvent>>,
    queued: Cell<usize>,
    pub(crate) buffer: RefCell<LiveBuffer>,
    pub(crate) recent: RefCell<RecentIds>,
    suspect: Cell<bool>,
    pub(crate) state: RefCell<Option<ChatState>>,
    pub(crate) phase: Cell<Phase>,
    pub(crate) error: RefCell<Option<String>>,
    pub(crate) last_contact: Cell<Option<UtcSeconds>>,
    pub(crate) flood_until: Cell<Option<UtcSeconds>>,
    pub(crate) recheck_requested: Cell<bool>,
    pub(crate) recheck_days: Cell<Option<u32>>,
    access_retry: Cell<Duration>,
    pub(crate) refetching: Cell<bool>,
    pub(crate) tail: RefCell<TailSlot>,
    exited: watch::Sender<bool>,
}

impl<G: TelegramGateway + 'static> ChatWorker<G> {
    pub(crate) fn new(env: Rc<Env<G>>, chat: TrackedChat) -> Rc<Self> {
        let store = WorkerStore::new(
            env.root.clone(),
            chat.chat_id,
            chat.folder_name.clone(),
            env.settings.max_chunk_bytes(),
            env.clock.clone(),
            env.io,
        );
        let (sender, receiver) = mpsc::unbounded_channel();
        let limits = env.limits;
        env.gateway
            .note_username(chat.chat_id, chat.username.as_deref());
        Rc::new(Self {
            signals: Signals::new(Rc::clone(&env.account_limited)),
            buffer: RefCell::new(LiveBuffer::new(
                limits.max_pending_events,
                limits.affected_ids,
            )),
            recent: RefCell::new(RecentIds::new(limits.recent_ids)),
            env,
            chat,
            store,
            lock: Mutex::new(()),
            sender,
            receiver: Mutex::new(receiver),
            queued: Cell::new(0),
            suspect: Cell::new(false),
            state: RefCell::new(None),
            phase: Cell::new(Phase::Recover),
            error: RefCell::new(None),
            last_contact: Cell::new(None),
            flood_until: Cell::new(None),
            recheck_requested: Cell::new(false),
            recheck_days: Cell::new(None),
            access_retry: Cell::new(CHAT_RETRY.first()),
            refetching: Cell::new(false),
            tail: RefCell::new(TailSlot::default()),
            exited: watch::channel(true).0,
        })
    }

    #[cfg(test)]
    pub(crate) fn pending_events(&self) -> usize {
        self.queued.get()
    }

    pub(crate) fn chat_id(&self) -> i64 {
        self.chat.chat_id
    }

    pub(crate) fn now(&self) -> UtcSeconds {
        use homedeck_chats::writer::Clock;
        self.env.clock.now()
    }

    pub(crate) fn touch(&self) {
        self.last_contact.set(Some(self.now()));
    }

    pub(crate) fn log(&self, level: Level, message: impl Into<String>) {
        self.env
            .notifier
            .log(level, "worker", Some(self.chat.chat_id), message);
    }

    /// Queues a live event; never blocks. Past the buffer's capacity the event is only
    /// counted, and an edit or a deletion is remembered by id (defect A3).
    pub(crate) fn submit(&self, event: ChatEvent) {
        self.touch();
        if self.queued.get() >= self.buffer.borrow().capacity() {
            let now = self.now();
            self.buffer.borrow_mut().note_dropped(&event, now);
            self.signals.poke();
            return;
        }
        self.queued.set(self.queued.get() + 1);
        let _ = self.sender.send(event);
    }

    pub(crate) fn pause(&self) {
        self.signals.pause();
    }

    pub(crate) fn resume(&self) {
        self.signals.resume();
    }

    pub(crate) fn pause_backfill(&self) {
        self.signals.pause_backfill();
    }

    pub(crate) fn resume_backfill(&self) {
        self.signals.resume_backfill();
    }

    pub(crate) fn request_refetch(&self) {
        self.signals.request_refetch();
    }

    pub(crate) fn request_recheck(&self, days: Option<u32>) {
        self.recheck_requested.set(true);
        self.recheck_days.set(days);
        self.signals.poke();
    }

    pub(crate) fn adopt(&self, state: ChatState) {
        *self.state.borrow_mut() = Some(state);
    }

    pub(crate) fn wait_exited(&self) -> impl Future<Output = ()> + use<G> {
        let mut exited = self.exited.subscribe();
        async move {
            let _ = exited.wait_for(|done| *done).await;
        }
    }

    /// Sleeps, unless a stop or a refetch comes first.
    pub(crate) async fn nap(&self, duration: Duration) -> HaltResult<()> {
        if duration.is_zero() {
            return self.signals.raise_if_interrupted();
        }
        tokio::select! {
            () = tokio::time::sleep(duration) => {}
            () = self.signals.wait_until(|signals| signals.stopping() || signals.refetch_requested()) => {}
        }
        self.signals.raise_if_interrupted()
    }

    /// One call to Telegram; a flood wait is slept off exactly as asked and the same call
    /// repeated (the library sleeps off the short ones itself, so these are the long ones).
    pub(crate) async fn call<T>(
        &self,
        mut operation: impl AsyncFnMut() -> Result<T, GatewayError>,
    ) -> HaltResult<T> {
        loop {
            self.signals.raise_if_interrupted()?;
            match operation().await {
                Err(GatewayError::FloodWait(seconds)) => {
                    self.log(Level::Warning, format!("flood wait {seconds} s"));
                    if seconds > LONG_FLOOD_SECONDS {
                        self.env.notifier.notify(
                            Level::Warning,
                            Some(self.chat.chat_id),
                            "flood_wait",
                            format!("Telegram asked to wait {seconds} s; this chat sleeps"),
                        );
                    }
                    self.flood_until
                        .set(Some(UtcSeconds(self.now().0 + i64::from(seconds))));
                    let slept = self.nap(Duration::from_secs(u64::from(seconds))).await;
                    self.flood_until.set(None);
                    slept?;
                }
                Err(error) => return Err(error.into()),
                Ok(value) => return Ok(value),
            }
        }
    }

    pub(crate) async fn run(self: &Rc<Self>) -> HaltResult<()> {
        self.exited.send_replace(false);
        let outcome = self.supervise().await;
        self.cancel_tail().await;
        self.drain();
        if self.flush().await.is_err() {
            self.log(Level::Error, "the final flush failed");
        }
        self.exited.send_replace(true);
        match outcome {
            Err(Halt::Stop) => Ok(()),
            Err(Halt::Gateway(GatewayError::SessionRevoked)) => {
                *self.error.borrow_mut() = Some("session_revoked".to_string());
                Err(Halt::Gateway(GatewayError::SessionRevoked))
            }
            Err(other) => {
                *self.error.borrow_mut() = Some(other.code().to_string());
                Err(other)
            }
            Ok(()) => Ok(()),
        }
    }

    async fn supervise(self: &Rc<Self>) -> HaltResult<()> {
        let mut phase: Option<Phase> = None;
        loop {
            if self.signals.stopping() {
                return Ok(());
            }
            let stepped = phase.is_some();
            let outcome = match phase {
                None => self.initial_phase().await,
                Some(current) => self.step(current).await,
            };
            match outcome {
                Ok(next) => {
                    phase = Some(next);
                    if stepped {
                        *self.error.borrow_mut() = None;
                        self.access_retry.set(CHAT_RETRY.first());
                    }
                }
                Err(Halt::Stop) => return Ok(()),
                Err(Halt::Refetch) => {
                    self.cancel_tail().await;
                    self.signals.clear_refetch();
                    self.refetching.set(true);
                    phase = Some(Phase::HeadBackfill);
                }
                Err(Halt::State(_)) => {
                    self.log(
                        Level::Warning,
                        "state.json is not available; checking again",
                    );
                    self.cancel_tail().await;
                    let watch = &self.env.settings.watch;
                    let wait = Duration::from_secs(
                        watch
                            .check_every_seconds
                            .saturating_mul(u64::from(watch.confirm_checks)),
                    );
                    self.nap(wait).await?;
                    phase = None;
                }
                Err(Halt::Gateway(GatewayError::AccessLost)) => {
                    self.cancel_tail().await;
                    self.mark_no_access().await;
                    self.wait_for_access_retry().await;
                    phase = self
                        .signals
                        .refetch_requested()
                        .then_some(Phase::HeadBackfill);
                    if phase.is_some() {
                        self.refetching.set(true);
                    }
                    self.signals.clear_refetch();
                }
                Err(Halt::Gateway(GatewayError::PeerFlood)) => {
                    self.on_account_limited();
                    self.cancel_tail().await;
                    self.signals
                        .wait_until(|signals| !signals.backfill_held() || signals.stopping())
                        .await;
                    self.signals.raise_if_interrupted()?;
                    phase = Some(self.phase.get());
                }
                Err(other) => return Err(other),
            }
        }
    }

    pub(crate) fn on_account_limited(&self) {
        if !self.env.account_limited.replace(true) {
            self.env.notifier.notify(
                Level::Warning,
                None,
                "peer_flood",
                "Telegram limits the account; every history download is paused",
            );
        }
        *self.error.borrow_mut() = Some("peer_flood".to_string());
        self.signals.poke();
    }

    async fn step(self: &Rc<Self>, phase: Phase) -> HaltResult<Phase> {
        match phase {
            Phase::HeadBackfill => {
                self.head_backfill().await?;
                Ok(Phase::CatchUp)
            }
            Phase::Live => self.live().await,
            _ => {
                self.catch_up().await?;
                Ok(Phase::Live)
            }
        }
    }

    async fn initial_phase(self: &Rc<Self>) -> HaltResult<Phase> {
        if !self.store.resolve_folder()?.is_dir() {
            return Ok(Phase::HeadBackfill);
        }
        let _guard = self.lock.lock().await;
        let state = self.store.recover(&self.chat.title).await?;
        self.adopt(state.clone());
        drop(_guard);
        self.log(Level::Info, format!("recovered, last id {}", state.last_id));
        if state.phase == Phase::Paused.as_str() {
            self.signals.restore_pause();
        }
        let interrupted_head = state.phase == Phase::HeadBackfill.as_str() && !state.backfill.done;
        let never_started = state.last_id == 0 && state.chunks.is_empty() && !state.backfill.done;
        Ok(if interrupted_head || never_started {
            Phase::HeadBackfill
        } else {
            Phase::CatchUp
        })
    }

    /// A safe point of the long phases: stops, refetches and pauses are looked at here. A
    /// paused worker gives its backfill slot back while it waits.
    pub(crate) async fn checkpoint(
        &self,
        mut slot: Option<&mut crate::slots::SlotHolder>,
    ) -> HaltResult<()> {
        self.signals.raise_if_interrupted()?;
        if self.signals.paused() {
            let held = slot.as_ref().is_some_and(|slot| slot.held());
            if let Some(slot) = slot.as_deref_mut() {
                slot.release();
            }
            self.park().await?;
            if held && let Some(slot) = slot {
                slot.acquire().await;
            }
        }
        Ok(())
    }

    /// Waits for `resume`. A stop while parked leaves `paused` in `state.json`, so the next
    /// start stays paused too.
    async fn park(&self) -> HaltResult<()> {
        self.flush().await?;
        let previous = self.phase.get();
        self.persist_phase(Phase::Paused).await?;
        self.signals
            .wait_until(|signals| {
                !signals.paused() || signals.stopping() || signals.refetch_requested()
            })
            .await;
        self.signals.raise_if_interrupted()?;
        self.persist_phase(previous).await
    }

    pub(crate) async fn set_phase(&self, phase: Phase) -> HaltResult<()> {
        self.phase.set(phase);
        self.persist_phase(phase).await
    }

    async fn persist_phase(&self, phase: Phase) -> HaltResult<()> {
        let _guard = self.lock.lock().await;
        let mut state = self.store.require()?;
        if state.phase != phase.as_str() {
            state.phase = phase.as_str().to_string();
            state = self.store.save(&state)?;
        }
        self.adopt(state);
        Ok(())
    }

    async fn mark_no_access(&self) {
        self.phase.set(Phase::NoAccess);
        {
            let _guard = self.lock.lock().await;
            if let Ok(Some(mut state)) = self.store.load() {
                state.phase = Phase::NoAccess.as_str().to_string();
                if let Ok(saved) = self.store.save(&state) {
                    self.adopt(saved);
                }
            }
        }
        *self.error.borrow_mut() = Some("no_access".to_string());
        self.env.notifier.notify(
            Level::Error,
            Some(self.chat.chat_id),
            "no_access",
            "No access to the chat; data kept",
        );
    }

    /// Drops live events until a stop, a refetch or the next access retry; the delay doubles
    /// each time, up to an hour.
    async fn wait_for_access_retry(&self) {
        let delay = self.access_retry.get();
        self.access_retry.set(CHAT_RETRY.after(delay));
        let deadline = tokio::time::Instant::now() + delay;
        let mut receiver = self.receiver.lock().await;
        let mut changes = self.signals.subscribe();
        while !self.signals.stopping() && !self.signals.refetch_requested() {
            tokio::select! {
                () = tokio::time::sleep_until(deadline) => return,
                event = receiver.recv() => {
                    if event.is_some() {
                        self.queued.set(self.queued.get().saturating_sub(1));
                    }
                }
                _ = changes.changed() => {}
            }
        }
    }
}

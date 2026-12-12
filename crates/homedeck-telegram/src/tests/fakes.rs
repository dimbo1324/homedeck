//! The scripted gateway, a disk that reads the real folder, and a harness that builds a
//! worker over a temporary archive. Everything is invented data.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::future::Future;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use homedeck_chats::layout::{chat_folder_name, list_parts};
use homedeck_chats::reader::iter_records;
use homedeck_chats::textnorm::slugify;
use homedeck_chats::{MessageRecord, Record, UtcSeconds};
use tokio::sync::mpsc;

use crate::clock::{SharedClock, VirtualClock};
use crate::env::{Env, Limits};
use crate::error::GatewayError;
use crate::events::{Notifier, ServiceEvent};
use crate::gateway::{
    ChatEvent, DialogInfo, InviteCheck, MediaOutcome, MediaSink, SignInOutcome, TelegramGateway,
};
use crate::io::IoMode;
use crate::secret::SecretString;
use crate::settings::TelegramSettings;
use crate::slots::BackfillSlots;
use crate::worker::{ChatWorker, TrackedChat};

pub(crate) fn t0() -> i64 {
    UtcSeconds::parse("2026-12-01T12:00:00Z")
        .expect("a valid date")
        .0
}

pub(crate) const CHAT: i64 = -1_001_234_567_890;

pub(crate) fn message(chat_id: i64, id: i64, date: i64, text: &str) -> MessageRecord {
    MessageRecord {
        chat_id,
        msg_id: id,
        date: UtcSeconds(date),
        fetched_at: UtcSeconds(date),
        text: text.to_string(),
        edit_date: None,
        sender_id: Some(101),
        sender_name: None,
        sender_username: None,
        reply_to_msg_id: None,
        topic_id: None,
        grouped_id: None,
        forwarded: false,
        service: None,
        link: None,
        media: None,
    }
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Call {
    pub name: &'static str,
    pub chat_id: i64,
    pub before: Option<i64>,
    pub min_id: i64,
    pub after: i64,
    pub limit: usize,
    pub at: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Fault {
    Flood(u32),
    AccessLost,
    SessionRevoked,
    PeerFlood,
    Network,
}

impl Fault {
    fn error(&self) -> GatewayError {
        match self {
            Self::Flood(seconds) => GatewayError::FloodWait(*seconds),
            Self::AccessLost => GatewayError::AccessLost,
            Self::SessionRevoked => GatewayError::SessionRevoked,
            Self::PeerFlood => GatewayError::PeerFlood,
            Self::Network => GatewayError::Network,
        }
    }
}

#[derive(Default)]
pub(crate) struct DownloadScript {
    pub chunks: Vec<Vec<u8>>,
    pub fail_after: Option<usize>,
    pub honours_limit: bool,
}

#[derive(Default)]
struct Inner {
    chats: HashMap<i64, BTreeMap<i64, MessageRecord>>,
    dialogs: Vec<DialogInfo>,
    usernames: HashMap<String, DialogInfo>,
    invites: HashMap<String, InviteCheck>,
    calls: Vec<Call>,
    counts: HashMap<&'static str, usize>,
    faults: VecDeque<(&'static str, usize, Fault)>,
    downloads: HashMap<(i64, i64), DownloadScript>,
    authorized: bool,
    password_required: bool,
    expected_code: String,
    expected_password: String,
    empty_by_id: bool,
    fail_by_id: bool,
    after_slack: i64,
    blackout: bool,
}

type Observer = Box<dyn Fn(&Call)>;

pub(crate) struct ScriptedGateway {
    inner: RefCell<Inner>,
    started: tokio::time::Instant,
    events_rx: tokio::sync::Mutex<mpsc::UnboundedReceiver<ChatEvent>>,
    observer: RefCell<Option<Observer>>,
    pub(crate) saved_states: Cell<usize>,
}

impl ScriptedGateway {
    pub(crate) fn new_owned() -> Self {
        Self::build(mpsc::unbounded_channel().1)
    }

    pub(crate) fn new() -> Rc<Self> {
        Rc::new(Self::new_owned())
    }

    /// The test keeps the sending end and feeds live events from outside the thread.
    pub(crate) fn with_events(events_rx: mpsc::UnboundedReceiver<ChatEvent>) -> Self {
        Self::build(events_rx)
    }

    fn build(events_rx: mpsc::UnboundedReceiver<ChatEvent>) -> Self {
        Self {
            inner: RefCell::new(Inner {
                authorized: true,
                ..Inner::default()
            }),
            started: tokio::time::Instant::now(),
            events_rx: tokio::sync::Mutex::new(events_rx),
            observer: RefCell::new(None),
            saved_states: Cell::new(0),
        }
    }

    pub(crate) fn set_messages(&self, chat_id: i64, messages: Vec<MessageRecord>) {
        let map = messages
            .into_iter()
            .map(|record| (record.msg_id, record))
            .collect();
        self.inner.borrow_mut().chats.insert(chat_id, map);
    }

    pub(crate) fn remove_message(&self, chat_id: i64, id: i64) {
        self.inner
            .borrow_mut()
            .chats
            .entry(chat_id)
            .or_default()
            .remove(&id);
    }

    pub(crate) fn fail(&self, method: &'static str, nth: usize, fault: Fault) {
        self.inner
            .borrow_mut()
            .faults
            .push_back((method, nth, fault));
    }

    pub(crate) fn observe(&self, observer: impl Fn(&Call) + 'static) {
        *self.observer.borrow_mut() = Some(Box::new(observer));
    }

    pub(crate) fn set_dialogs(&self, dialogs: Vec<DialogInfo>) {
        self.inner.borrow_mut().dialogs = dialogs;
    }

    pub(crate) fn set_username(&self, name: &str, dialog: DialogInfo) {
        self.inner
            .borrow_mut()
            .usernames
            .insert(name.to_string(), dialog);
    }

    pub(crate) fn set_invite(&self, hash: &str, check: InviteCheck) {
        self.inner
            .borrow_mut()
            .invites
            .insert(hash.to_string(), check);
    }

    pub(crate) fn script_download(&self, chat_id: i64, msg_id: i64, script: DownloadScript) {
        self.inner
            .borrow_mut()
            .downloads
            .insert((chat_id, msg_id), script);
    }

    pub(crate) fn script_login(&self, authorized: bool, code: &str, password: Option<&str>) {
        let mut inner = self.inner.borrow_mut();
        inner.authorized = authorized;
        inner.expected_code = code.to_string();
        inner.password_required = password.is_some();
        inner.expected_password = password.unwrap_or_default().to_string();
    }

    /// `history_after` also returns this many ids at or below the bound, as a sloppy server
    /// might.
    pub(crate) fn slack_after(&self, slack: i64) {
        self.inner.borrow_mut().after_slack = slack;
    }

    /// `history_before` answers with nothing, as after a failure that looks like success.
    pub(crate) fn blackout(&self, on: bool) {
        self.inner.borrow_mut().blackout = on;
    }

    pub(crate) fn by_id_returns_nothing(&self, fail: bool) {
        let mut inner = self.inner.borrow_mut();
        inner.empty_by_id = !fail;
        inner.fail_by_id = fail;
    }

    pub(crate) fn calls(&self) -> Vec<Call> {
        self.inner.borrow().calls.clone()
    }

    pub(crate) fn calls_of(&self, name: &str) -> Vec<Call> {
        self.calls()
            .into_iter()
            .filter(|call| call.name == name)
            .collect()
    }

    pub(crate) fn count(&self, name: &str) -> usize {
        self.inner.borrow().counts.get(name).copied().unwrap_or(0)
    }

    fn enter(
        &self,
        name: &'static str,
        chat_id: i64,
        before: Option<i64>,
        min_id: i64,
        after: i64,
        limit: usize,
    ) -> Result<(), GatewayError> {
        let call = Call {
            name,
            chat_id,
            before,
            min_id,
            after,
            limit,
            at: tokio::time::Instant::now()
                .duration_since(self.started)
                .as_secs_f64(),
        };
        if let Some(observer) = self.observer.borrow().as_ref() {
            observer(&call);
        }
        let mut inner = self.inner.borrow_mut();
        let number = {
            let counter = inner.counts.entry(name).or_insert(0);
            *counter += 1;
            *counter
        };
        inner.calls.push(call);
        if let Some(position) = inner
            .faults
            .iter()
            .position(|(method, nth, _)| *method == name && *nth == number)
        {
            let (_, _, fault) = inner
                .faults
                .remove(position)
                .expect("the position was just found");
            return Err(fault.error());
        }
        Ok(())
    }
}

impl TelegramGateway for ScriptedGateway {
    async fn connect(&self) -> Result<(), GatewayError> {
        self.enter("connect", 0, None, 0, 0, 0)
    }

    async fn reconnect(&self) -> Result<(), GatewayError> {
        self.enter("reconnect", 0, None, 0, 0, 0)
    }

    async fn shutdown(&self) {}

    async fn is_authorized(&self) -> Result<bool, GatewayError> {
        self.enter("is_authorized", 0, None, 0, 0, 0)?;
        Ok(self.inner.borrow().authorized)
    }

    async fn request_login_code(&self, _phone: &str) -> Result<(), GatewayError> {
        self.enter("request_login_code", 0, None, 0, 0, 0)
    }

    async fn sign_in(&self, code: &str) -> Result<SignInOutcome, GatewayError> {
        self.enter("sign_in", 0, None, 0, 0, 0)?;
        let inner = self.inner.borrow();
        if code != inner.expected_code {
            return Err(GatewayError::WrongCode);
        }
        Ok(if inner.password_required {
            SignInOutcome::PasswordRequired
        } else {
            SignInOutcome::Authorized
        })
    }

    async fn check_password(&self, password: &SecretString) -> Result<(), GatewayError> {
        self.enter("check_password", 0, None, 0, 0, 0)?;
        if password.expose() == self.inner.borrow().expected_password {
            self.inner.borrow_mut().authorized = true;
            Ok(())
        } else {
            Err(GatewayError::WrongPassword)
        }
    }

    async fn sign_out(&self) -> Result<(), GatewayError> {
        self.enter("sign_out", 0, None, 0, 0, 0)?;
        self.inner.borrow_mut().authorized = false;
        Ok(())
    }

    async fn list_dialogs(&self) -> Result<Vec<DialogInfo>, GatewayError> {
        self.enter("list_dialogs", 0, None, 0, 0, 0)?;
        Ok(self.inner.borrow().dialogs.clone())
    }

    async fn resolve_username(&self, username: &str) -> Result<Option<DialogInfo>, GatewayError> {
        self.enter("resolve_username", 0, None, 0, 0, 0)?;
        Ok(self.inner.borrow().usernames.get(username).cloned())
    }

    async fn check_invite(&self, invite_hash: &str) -> Result<InviteCheck, GatewayError> {
        self.enter("check_invite", 0, None, 0, 0, 0)?;
        Ok(self
            .inner
            .borrow()
            .invites
            .get(invite_hash)
            .cloned()
            .unwrap_or(InviteCheck::Invalid))
    }

    async fn newest_id(&self, chat_id: i64) -> Result<i64, GatewayError> {
        self.enter("newest_id", chat_id, None, 0, 0, 0)?;
        Ok(self
            .inner
            .borrow()
            .chats
            .get(&chat_id)
            .and_then(|chat| chat.keys().next_back().copied())
            .unwrap_or(0))
    }

    async fn history_before(
        &self,
        chat_id: i64,
        before_id: Option<i64>,
        min_id: i64,
        limit: usize,
    ) -> Result<Vec<MessageRecord>, GatewayError> {
        self.enter("history_before", chat_id, before_id, min_id, 0, limit)?;
        let inner = self.inner.borrow();
        let Some(chat) = inner.chats.get(&chat_id).filter(|_| !inner.blackout) else {
            return Ok(Vec::new());
        };
        Ok(chat
            .values()
            .rev()
            .filter(|record| {
                record.msg_id > min_id && before_id.is_none_or(|before| record.msg_id < before)
            })
            .take(limit)
            .cloned()
            .collect())
    }

    async fn history_after(
        &self,
        chat_id: i64,
        after_id: i64,
        limit: usize,
    ) -> Result<Vec<MessageRecord>, GatewayError> {
        self.enter("history_after", chat_id, None, 0, after_id, limit)?;
        let inner = self.inner.borrow();
        let Some(chat) = inner.chats.get(&chat_id) else {
            return Ok(Vec::new());
        };
        let slack = inner.after_slack;
        Ok(chat
            .values()
            .filter(|record| record.msg_id > after_id - slack)
            .take(limit)
            .cloned()
            .collect())
    }

    async fn messages_by_id(
        &self,
        chat_id: i64,
        ids: &[i64],
    ) -> Result<Vec<Option<MessageRecord>>, GatewayError> {
        self.enter("messages_by_id", chat_id, None, 0, 0, ids.len())?;
        let inner = self.inner.borrow();
        if inner.fail_by_id {
            return Err(GatewayError::Network);
        }
        let chat = inner.chats.get(&chat_id);
        Ok(ids
            .iter()
            .map(|id| {
                if inner.empty_by_id {
                    None
                } else {
                    chat.and_then(|chat| chat.get(id)).cloned()
                }
            })
            .collect())
    }

    async fn download_media(
        &self,
        chat_id: i64,
        msg_id: i64,
        limit_bytes: u64,
        sink: &mut dyn MediaSink,
    ) -> Result<MediaOutcome, GatewayError> {
        self.enter(
            "download_media",
            chat_id,
            None,
            0,
            msg_id,
            usize::try_from(limit_bytes).unwrap_or(usize::MAX),
        )?;
        let script = self.inner.borrow_mut().downloads.remove(&(chat_id, msg_id));
        let Some(script) = script else {
            return Ok(MediaOutcome::Unavailable);
        };
        let mut total = 0u64;
        for (index, chunk) in script.chunks.iter().enumerate() {
            if script.fail_after == Some(index) {
                return Err(GatewayError::Network);
            }
            total += chunk.len() as u64;
            if script.honours_limit && total > limit_bytes {
                return Ok(MediaOutcome::TooLarge);
            }
            sink.write(chunk)
                .map_err(|_| GatewayError::Unexpected("sink"))?;
        }
        Ok(MediaOutcome::Completed { bytes: total })
    }

    async fn next_event(&self) -> Result<ChatEvent, GatewayError> {
        self.enter("next_event", 0, None, 0, 0, 0)?;
        let mut receiver = self.events_rx.lock().await;
        receiver.recv().await.ok_or(GatewayError::Network)
    }

    async fn save_update_state(&self) -> Result<(), GatewayError> {
        self.saved_states.set(self.saved_states.get() + 1);
        Ok(())
    }
}

pub(crate) struct Harness {
    pub dir: tempfile::TempDir,
    pub gateway: Rc<ScriptedGateway>,
    pub env: Rc<Env<ScriptedGateway>>,
    pub events: crossbeam_channel::Receiver<ServiceEvent>,
    pub clock: SharedClock,
}

pub(crate) fn run<F: Future>(future: F) -> F::Output {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .start_paused(true)
        .build()
        .expect("a runtime");
    tokio::task::LocalSet::new().block_on(&runtime, future)
}

pub(crate) async fn nap(seconds: u64) {
    tokio::time::sleep(Duration::from_secs(seconds)).await;
}

pub(crate) fn harness(adjust: impl FnOnce(&mut TelegramSettings, &mut Limits)) -> Harness {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let gateway = ScriptedGateway::new();
    let mut settings = TelegramSettings::default();
    let mut limits = Limits::default();
    adjust(&mut settings, &mut limits);
    let (sender, events) = crossbeam_channel::unbounded();
    let clock = SharedClock::new(VirtualClock::new(t0() + 8 * 86_400));
    let slots = BackfillSlots::new(settings.backfill.max_parallel_chats);
    let env = Rc::new(Env {
        gateway: Rc::clone(&gateway),
        settings: Rc::new(settings),
        clock: clock.clone(),
        root: dir.path().to_path_buf(),
        slots,
        notifier: Notifier::new(sender),
        io: IoMode::Inline,
        limits,
        account_limited: Rc::new(Cell::new(false)),
    });
    Harness {
        dir,
        gateway,
        env,
        events,
        clock,
    }
}

impl Harness {
    pub(crate) fn chat(&self, chat_id: i64, title: &str) -> TrackedChat {
        TrackedChat {
            chat_id,
            title: title.to_string(),
            username: None,
            folder_name: chat_folder_name(&slugify(title), chat_id),
        }
    }

    pub(crate) fn worker(&self, chat_id: i64, title: &str) -> Rc<ChatWorker<ScriptedGateway>> {
        ChatWorker::new(Rc::clone(&self.env), self.chat(chat_id, title))
    }

    pub(crate) fn folder_of(&self, chat_id: i64, title: &str) -> PathBuf {
        self.dir.path().join(self.chat(chat_id, title).folder_name)
    }

    pub(crate) fn notifications(&self) -> Vec<(&'static str, String)> {
        self.events
            .try_iter()
            .filter_map(|event| match event {
                ServiceEvent::Notification { title, message, .. } => Some((title, message)),
                _ => None,
            })
            .collect()
    }
}

pub(crate) fn spawn_worker(
    worker: &Rc<ChatWorker<ScriptedGateway>>,
) -> tokio::task::JoinHandle<()> {
    let worker = Rc::clone(worker);
    tokio::task::spawn_local(async move {
        let _ = worker.run().await;
    })
}

/// Every record of a chat folder, in file order.
pub(crate) fn records_of(folder: &Path) -> Vec<Record> {
    let parts = list_parts(folder).unwrap_or_default();
    iter_records(&parts).filter_map(Result::ok).collect()
}

pub(crate) fn message_ids(folder: &Path) -> Vec<i64> {
    let mut ids: Vec<i64> = records_of(folder)
        .into_iter()
        .filter_map(|record| match record {
            Record::Message(message) => Some(message.msg_id),
            _ => None,
        })
        .collect();
    ids.sort_unstable();
    ids
}

pub(crate) fn state_of(folder: &Path) -> Option<homedeck_chats::ChatState> {
    homedeck_chats::state::load_state(folder).ok().flatten()
}

/// Steps virtual time by a second until `condition` holds, for at most `limit` seconds.
pub(crate) async fn until(limit: u64, mut condition: impl FnMut() -> bool) -> bool {
    for _ in 0..limit {
        if condition() {
            return true;
        }
        nap(1).await;
    }
    condition()
}

/// "Now" of the harness's clock: eight days after `t0`.
pub(crate) fn now0() -> i64 {
    t0() + 8 * 86_400
}

/// A chat folder as an earlier run would have left it: the messages, and a state with the
/// given phase.
pub(crate) fn seed(
    harness: &Harness,
    chat_id: i64,
    title: &str,
    messages: &[MessageRecord],
    phase: &str,
    backfill_done: bool,
) -> PathBuf {
    use homedeck_chats::writer::{ChunkWriter, FixedClock};
    let folder = harness.folder_of(chat_id, title);
    let writer = ChunkWriter::new(&folder, 20 * 1024 * 1024, FixedClock(UtcSeconds(now0())));
    let mut state = homedeck_chats::ChatState::new(chat_id, title, None, UtcSeconds(now0()));
    state.phase = phase.to_string();
    state.backfill.done = backfill_done;
    state.backfill.head_id = messages
        .iter()
        .map(|record| record.msg_id)
        .max()
        .unwrap_or(0);
    state.backfill.oldest_done_id = messages
        .iter()
        .map(|record| record.msg_id)
        .min()
        .unwrap_or(0);
    let records: Vec<Record> = messages.iter().cloned().map(Record::Message).collect();
    writer
        .append(&state, &records)
        .expect("the seed is written");
    folder
}

/// `count` messages of one chat, ids `first..first + count`, a second apart from `date0`.
pub(crate) fn run_of(chat_id: i64, first: i64, count: i64, date0: i64) -> Vec<MessageRecord> {
    (first..first + count)
        .map(|id| message(chat_id, id, date0 + id - first, &format!("note {id}")))
        .collect()
}

pub(crate) fn at(text: &str) -> i64 {
    UtcSeconds::parse(text).expect("a valid date").0
}

/// Sets the floor of a seeded chat, as a trim or "dig deeper" would.
pub(crate) fn set_floor(folder: &Path, floor: i64) {
    let mut state = state_of(folder).expect("a state");
    state.floor_id = floor;
    homedeck_chats::state::save_state(folder, &state).expect("the state is saved");
}

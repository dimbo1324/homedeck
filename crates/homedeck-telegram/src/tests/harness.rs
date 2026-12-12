//! A worker over a temporary archive, and the helpers that read what it wrote.

use std::cell::Cell;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use homedeck_chats::layout::{chat_folder_name, list_parts};
use homedeck_chats::reader::iter_records;
use homedeck_chats::textnorm::slugify;
use homedeck_chats::{MessageRecord, Record, UtcSeconds};

use super::fakes::{ScriptedGateway, message, t0};
use crate::clock::{SharedClock, VirtualClock};
use crate::env::{Env, Limits};
use crate::events::{Notifier, ServiceEvent};
use crate::io::IoMode;
use crate::settings::TelegramSettings;
use crate::slots::BackfillSlots;
use crate::worker::{ChatWorker, TrackedChat};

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

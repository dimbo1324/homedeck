//! Routes live events to the worker of their chat; everything else is dropped. That is the
//! first line of defence of "only the library is read".
//!
//! A deletion in a basic group or a private dialog arrives without a chat id. Its ids (and
//! nothing else) go to `_unrouted_deletes.jsonl`, which is capped: past 2 MiB only the
//! newest whole lines that fit in 1 MiB are kept.

use std::path::{Path, PathBuf};
use std::rc::Rc;

use homedeck_chats::fileio::{append_line, atomic_write};
use homedeck_chats::layout::unrouted_deletes_path;
use homedeck_chats::record::{DETECTED_EVENT, SCHEMA_VERSION};
use homedeck_chats::writer::Clock;
use serde::Serialize;

use crate::clock::SharedClock;
use crate::events::{Level, Notifier};
use crate::gateway::{ChatEvent, TelegramGateway};
use crate::io::{IoMode, run_blocking};
use crate::registry::Registry;

pub(crate) const UNROUTED_MAX_BYTES: u64 = 2 * 1024 * 1024;
pub(crate) const UNROUTED_KEEP_BYTES: u64 = 1024 * 1024;

#[derive(Serialize)]
struct UnroutedLine<'a> {
    v: u32,
    kind: &'static str,
    chat_id: Option<i64>,
    msg_ids: &'a [i64],
    detected_by: &'static str,
    fetched_at: String,
}

/// Once `path` is larger than `max_bytes`, keeps only its newest whole lines that fit in
/// `keep_bytes`. True when the file was shortened.
pub(crate) fn cap_jsonl(
    path: &Path,
    max_bytes: u64,
    keep_bytes: u64,
) -> homedeck_chats::Result<bool> {
    let io = |action, error| homedeck_chats::ChatsError::io(action, path, error);
    let size = std::fs::metadata(path)
        .map_err(|error| io("inspect", error))?
        .len();
    if size <= max_bytes {
        return Ok(false);
    }
    let data = std::fs::read(path).map_err(|error| io("read", error))?;
    let from = data
        .len()
        .saturating_sub(usize::try_from(keep_bytes).unwrap_or(usize::MAX))
        .saturating_sub(1);
    let start = data[from..]
        .iter()
        .position(|byte| *byte == b'\n')
        .map_or(data.len(), |offset| from + offset + 1);
    atomic_write(path, &data[start..])?;
    Ok(true)
}

fn append_unrouted(
    root: &Path,
    msg_ids: &[i64],
    now: homedeck_chats::UtcSeconds,
) -> homedeck_chats::Result<()> {
    let line = UnroutedLine {
        v: SCHEMA_VERSION,
        kind: "delete",
        chat_id: None,
        msg_ids,
        detected_by: DETECTED_EVENT,
        fetched_at: now.format_z(),
    };
    let mut bytes = serde_json::to_vec(&line).map_err(|error| {
        homedeck_chats::ChatsError::io("encode", root, std::io::Error::other(error))
    })?;
    bytes.push(b'\n');
    let path = unrouted_deletes_path(root);
    append_line(&path, &bytes)?;
    cap_jsonl(&path, UNROUTED_MAX_BYTES, UNROUTED_KEEP_BYTES)?;
    Ok(())
}

pub(crate) struct Router<G> {
    registry: Rc<Registry<G>>,
    root: PathBuf,
    clock: SharedClock,
    io: IoMode,
    notifier: Notifier,
}

impl<G: TelegramGateway + 'static> Router<G> {
    pub(crate) fn new(
        registry: Rc<Registry<G>>,
        root: PathBuf,
        clock: SharedClock,
        io: IoMode,
        notifier: Notifier,
    ) -> Self {
        Self {
            registry,
            root,
            clock,
            io,
            notifier,
        }
    }

    /// A failure inside the router never stops the intake of events: it is logged and the
    /// next event is handled.
    pub(crate) async fn handle(&self, event: ChatEvent) {
        let chat_id = match &event {
            ChatEvent::Gap => {
                for worker in self.registry.all() {
                    worker.submit(ChatEvent::Gap);
                }
                return;
            }
            ChatEvent::New(message) | ChatEvent::Edited(message) => message.chat_id,
            ChatEvent::Deleted {
                chat_id: Some(chat_id),
                ..
            } => *chat_id,
            ChatEvent::Deleted {
                chat_id: None,
                msg_ids,
            } => {
                let (root, ids, now) = (self.root.clone(), msg_ids.clone(), self.clock.now());
                let count = ids.len();
                match run_blocking(self.io, move || append_unrouted(&root, &ids, now)).await {
                    Ok(Ok(())) => self.notifier.log(
                        Level::Info,
                        "router",
                        None,
                        format!("unrouted delete stored: {count} ids"),
                    ),
                    _ => self.notifier.log(
                        Level::Error,
                        "router",
                        None,
                        "an unrouted delete could not be stored",
                    ),
                }
                return;
            }
        };
        if let Some(worker) = self.registry.get(chat_id) {
            worker.submit(event);
        }
    }
}

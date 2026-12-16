//! Media (off by default): one file at a time, only the chosen types, never beyond the size
//! limit, never visible before it is safe.
//!
//! The two ChatImport defects this replaces: the size was taken from an old record, and an
//! unknown size meant "download" (SEC-2); and the file landed in its final place before it
//! got its neutral extension and its mark (SEC-1). Here the size comes from the message as
//! it is now, an unknown one means "skip", the bytes are counted while they arrive, and the
//! file is written to a hidden staging folder and moved only when it is complete.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use homedeck_chats::layout::{MEDIA_DIR, iter_chat_folders, list_parts};
use homedeck_chats::media_files::{mark_downloaded, media_month_dir, unique_media_path};
use homedeck_chats::reader::read_appended;
use homedeck_chats::record::MediaSavedRecord;
use homedeck_chats::{MediaInfo, Record, UtcSeconds};

use crate::env::Env;
use crate::error::GatewayError;
use crate::events::Level;
use crate::gateway::{MediaOutcome, MediaSink, TelegramGateway};
use crate::halt::{Halt, HaltResult};
use crate::io::run_blocking;
use crate::registry::Registry;
use crate::settings::MIB;
use crate::worker::ChatWorker;

pub(crate) const STAGING_DIR: &str = ".staging";
pub(crate) const STAGING_MAX_AGE: i64 = 86_400;
const DOWNLOAD_PAUSE: Duration = Duration::from_secs(2);
const IDLE_PAUSE: Duration = Duration::from_secs(5);
const MAX_ATTEMPTS: u32 = 3;
const TAIL_BYTES: u64 = 64;

struct Pending {
    month: String,
}

struct PartMark {
    size: u64,
    modified: Option<std::time::SystemTime>,
    offset: u64,
    tail: Vec<u8>,
}

#[derive(Default)]
struct ChatScan {
    parts: BTreeMap<String, PartMark>,
    done: HashSet<i64>,
    pending: BTreeMap<i64, Pending>,
}

fn tail_before(path: &Path, offset: u64) -> std::io::Result<Vec<u8>> {
    let start = offset.saturating_sub(TAIL_BYTES);
    let mut file = File::open(path)?;
    file.seek(SeekFrom::Start(start))?;
    let mut tail = vec![0; usize::try_from(offset - start).unwrap_or(0)];
    file.read_exact(&mut tail)?;
    Ok(tail)
}

/// Reads what was appended since the last look; a part that changed in any other way (a
/// month rewritten by a merge) starts a full rescan. False when a rescan is needed.
fn scan_parts(
    folder: &Path,
    scan: &mut ChatScan,
    wanted: &dyn Fn(&MediaInfo) -> bool,
) -> homedeck_chats::Result<bool> {
    let paths = list_parts(folder)?;
    let names: Vec<String> = paths
        .iter()
        .filter_map(|path| {
            path.file_name()
                .map(|name| name.to_string_lossy().into_owned())
        })
        .collect();
    if scan.parts.keys().any(|known| !names.contains(known)) {
        return Ok(false);
    }
    for (path, name) in paths.iter().zip(&names) {
        let Ok(meta) = fs::metadata(path) else {
            return Ok(false);
        };
        let (size, modified) = (meta.len(), meta.modified().ok());
        let start = match scan.parts.get(name) {
            None => 0,
            Some(mark) if mark.size == size && mark.modified == modified => continue,
            Some(mark)
                if size > mark.size
                    && tail_before(path, mark.offset).is_ok_and(|tail| tail == mark.tail) =>
            {
                mark.offset
            }
            Some(_) => return Ok(false),
        };
        let (records, end) = read_appended(path, start)?;
        for record in records {
            match record {
                Record::MediaSaved(saved) => {
                    scan.done.insert(saved.msg_id);
                    scan.pending.remove(&saved.msg_id);
                }
                Record::Message(message) => {
                    if let Some(info) = message.media
                        && !scan.done.contains(&message.msg_id)
                        && wanted(&info)
                    {
                        scan.pending.insert(
                            message.msg_id,
                            Pending {
                                month: message.date.month_key(),
                            },
                        );
                    }
                }
                _ => {}
            }
        }
        let tail = tail_before(path, end).unwrap_or_default();
        scan.parts.insert(
            name.clone(),
            PartMark {
                size,
                modified,
                offset: end,
                tail,
            },
        );
    }
    Ok(true)
}

/// Counts the bytes as they arrive and refuses the one that crosses the limit, whatever the
/// gateway says the file's size is.
struct StagingSink {
    file: File,
    bytes: u64,
    limit: u64,
    exceeded: bool,
}

impl MediaSink for StagingSink {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<()> {
        self.bytes += bytes.len() as u64;
        if self.bytes > self.limit {
            self.exceeded = true;
            return Err(std::io::Error::other("the file is larger than the limit"));
        }
        self.file.write_all(bytes)
    }
}

/// The hidden file a download goes to; removed on drop unless it was published.
struct Staged {
    path: PathBuf,
    published: bool,
}

impl Drop for Staged {
    fn drop(&mut self) {
        if !self.published {
            let _ = fs::remove_file(&self.path);
        }
    }
}

fn extension_of(info: &MediaInfo) -> String {
    info.file_name
        .as_deref()
        .and_then(|name| Path::new(name).extension())
        .map(|extension| format!(".{}", extension.to_string_lossy()))
        .unwrap_or_default()
}

/// Removes staging files older than a day, in every chat folder. Run at start.
pub(crate) fn clean_staging(root: &Path, now: UtcSeconds) -> usize {
    let mut removed = 0;
    for folder in iter_chat_folders(root).unwrap_or_default() {
        let staging = folder.join(MEDIA_DIR).join(STAGING_DIR);
        let Ok(entries) = fs::read_dir(&staging) else {
            continue;
        };
        for entry in entries.flatten() {
            let old = entry
                .metadata()
                .ok()
                .and_then(|meta| meta.modified().ok())
                .and_then(|modified| modified.duration_since(std::time::UNIX_EPOCH).ok())
                .is_some_and(|age| {
                    i64::try_from(age.as_secs()).unwrap_or(i64::MAX) < now.0 - STAGING_MAX_AGE
                });
            if old
                && entry.file_type().is_ok_and(|kind| kind.is_file())
                && fs::remove_file(entry.path()).is_ok()
            {
                removed += 1;
            }
        }
    }
    removed
}

pub(crate) struct MediaDownloader<G> {
    env: Rc<Env<G>>,
    registry: Rc<Registry<G>>,
    paused: Rc<std::cell::Cell<bool>>,
    scans: HashMap<i64, ChatScan>,
    attempts: HashMap<(i64, i64), u32>,
    no_access: HashSet<i64>,
    cursor: usize,
    counter: u64,
}

impl<G: TelegramGateway + 'static> MediaDownloader<G> {
    pub(crate) fn new(
        env: Rc<Env<G>>,
        registry: Rc<Registry<G>>,
        paused: Rc<std::cell::Cell<bool>>,
    ) -> Self {
        Self {
            env,
            registry,
            paused,
            scans: HashMap::new(),
            attempts: HashMap::new(),
            no_access: HashSet::new(),
            cursor: 0,
            counter: 0,
        }
    }

    fn limit_bytes(&self) -> u64 {
        self.env.settings.media.max_file_mb.saturating_mul(MIB)
    }

    /// Chosen type, and a size that is known and within the limit.
    fn wanted(&self, info: &MediaInfo) -> bool {
        let limit = i64::try_from(self.limit_bytes()).unwrap_or(i64::MAX);
        self.env.settings.media.types.contains(&info.kind)
            && info.size.is_some_and(|size| size <= limit)
    }

    pub(crate) async fn run(&mut self) {
        loop {
            let idle =
                self.paused.get() || !self.env.settings.media.enabled || self.registry.len() == 0;
            if !idle && self.download_next().await {
                tokio::time::sleep(DOWNLOAD_PAUSE).await;
            } else {
                tokio::time::sleep(IDLE_PAUSE).await;
            }
        }
    }

    /// One file of the next chat that has one pending; true when a download was attempted.
    pub(crate) async fn download_next(&mut self) -> bool {
        let workers = self.registry.all();
        for offset in 0..workers.len() {
            if self.paused.get() {
                return false;
            }
            let worker = &workers[(self.cursor + offset) % workers.len()];
            if self.no_access.contains(&worker.chat_id()) {
                continue;
            }
            if self.download_one(worker).await {
                self.cursor = (self.cursor + offset + 1) % workers.len();
                return true;
            }
        }
        false
    }

    async fn refresh(&mut self, worker: &ChatWorker<G>) -> HaltResult<()> {
        let folder = worker.store.resolve_folder()?;
        let mut scan = self.scans.remove(&worker.chat_id()).unwrap_or_default();
        let (kinds, limit) = (self.env.settings.media.types.clone(), self.limit_bytes());
        let scanned = run_blocking(self.env.io, move || {
            let wanted = |info: &MediaInfo| {
                kinds.contains(&info.kind)
                    && info
                        .size
                        .is_some_and(|size| i64::try_from(limit).is_ok_and(|limit| size <= limit))
            };
            let mut ok = scan_parts(&folder, &mut scan, &wanted);
            if matches!(ok, Ok(false)) {
                scan = ChatScan::default();
                ok = scan_parts(&folder, &mut scan, &wanted);
            }
            ok.map(|_| scan)
        })
        .await??;
        self.scans.insert(worker.chat_id(), scanned);
        Ok(())
    }

    async fn download_one(&mut self, worker: &Rc<ChatWorker<G>>) -> bool {
        if self.refresh(worker).await.is_err() {
            return false;
        }
        let chat_id = worker.chat_id();
        let Ok(Some(state)) = worker.store.load() else {
            return false;
        };
        let candidates: Vec<i64> = self
            .scans
            .get(&chat_id)
            .map(|scan| scan.pending.keys().copied().collect())
            .unwrap_or_default();
        for msg_id in candidates {
            if msg_id < state.floor_id
                || self.attempts.get(&(chat_id, msg_id)).copied().unwrap_or(0) >= MAX_ATTEMPTS
            {
                continue;
            }
            match self.fetch(worker, msg_id).await {
                Ok(()) => {}
                Err(Halt::Gateway(GatewayError::FloodWait(seconds))) => {
                    self.env.notifier.log(
                        Level::Warning,
                        "media",
                        Some(chat_id),
                        format!("flood wait {seconds} s"),
                    );
                    tokio::time::sleep(Duration::from_secs(u64::from(seconds))).await;
                    return false;
                }
                Err(Halt::Gateway(GatewayError::AccessLost)) => {
                    self.no_access.insert(chat_id);
                    return false;
                }
                Err(error) => {
                    let attempts = self.attempts.entry((chat_id, msg_id)).or_insert(0);
                    *attempts += 1;
                    self.env.notifier.log(
                        Level::Warning,
                        "media",
                        Some(chat_id),
                        format!("a download failed ({})", error.code()),
                    );
                }
            }
            return true;
        }
        false
    }

    fn settle(&mut self, chat_id: i64, msg_id: i64) {
        if let Some(scan) = self.scans.get_mut(&chat_id) {
            scan.done.insert(msg_id);
            scan.pending.remove(&msg_id);
        }
    }

    async fn fetch(&mut self, worker: &Rc<ChatWorker<G>>, msg_id: i64) -> HaltResult<()> {
        let chat_id = worker.chat_id();
        let Some(pending) = self
            .scans
            .get(&chat_id)
            .and_then(|scan| scan.pending.get(&msg_id))
        else {
            return Ok(());
        };
        let month = pending.month.clone();
        let limit = self.limit_bytes();
        let ids = [msg_id];
        let current = worker
            .call(async || self.env.gateway.messages_by_id(chat_id, &ids).await)
            .await?;
        let info = match current
            .into_iter()
            .next()
            .flatten()
            .and_then(|message| message.media)
        {
            Some(info) if self.wanted(&info) => info,
            _ => {
                self.settle(chat_id, msg_id);
                return Ok(());
            }
        };

        let folder = worker.store.resolve_folder()?;
        let staging_dir = folder.join(MEDIA_DIR).join(STAGING_DIR);
        fs::create_dir_all(&staging_dir)
            .map_err(|error| homedeck_chats::ChatsError::io("create", &staging_dir, error))?;
        self.counter += 1;
        let path = staging_dir.join(format!(
            "{}-{}.part",
            self.env.clock_seconds(),
            self.counter
        ));
        let file = File::create(&path)
            .map_err(|error| homedeck_chats::ChatsError::io("create", &path, error))?;
        let mut staged = Staged {
            path,
            published: false,
        };
        let mut sink = StagingSink {
            file,
            bytes: 0,
            limit,
            exceeded: false,
        };
        let outcome = self
            .env
            .gateway
            .download_media(chat_id, msg_id, limit, &mut sink)
            .await;
        let exceeded = sink.exceeded;
        drop(sink);
        match outcome {
            Err(_) if exceeded => {}
            Err(error) => return Err(error.into()),
            Ok(MediaOutcome::Completed { .. }) if !exceeded => {}
            Ok(_) => {}
        }
        if exceeded || !matches!(outcome, Ok(MediaOutcome::Completed { .. })) {
            self.env.notifier.log(
                Level::Info,
                "media",
                Some(chat_id),
                "a file was skipped: unavailable or beyond the limit",
            );
            self.settle(chat_id, msg_id);
            return Ok(());
        }

        let _guard = worker.lock.lock().await;
        let state = worker.store.require()?;
        if msg_id < state.floor_id {
            self.settle(chat_id, msg_id);
            return Ok(());
        }
        let month_dir = media_month_dir(&folder, &month);
        fs::create_dir_all(&month_dir)
            .map_err(|error| homedeck_chats::ChatsError::io("create", &month_dir, error))?;
        let target = unique_media_path(&month_dir, msg_id, &extension_of(&info), &info.kind);
        if mark_downloaded(&staged.path).is_err() {
            self.env.notifier.log(
                Level::Warning,
                "media",
                Some(chat_id),
                "the download mark could not be set",
            );
        }
        fs::rename(&staged.path, &target)
            .map_err(|error| homedeck_chats::ChatsError::io("publish", &target, error))?;
        staged.published = true;
        let name = target
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        let record = Record::MediaSaved(MediaSavedRecord {
            chat_id,
            msg_id,
            file: format!("{MEDIA_DIR}/{month}/{name}"),
            fetched_at: worker.now(),
        });
        let written = worker.store.append(&state, vec![record]).await?;
        worker.adopt(written);
        self.settle(chat_id, msg_id);
        Ok(())
    }
}

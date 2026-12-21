//! The indexing engine: one pass looks at every chat whose `state.json` changed, reads the
//! new lines of its parts, and moves them into Postgres and onto the bus.
//!
//! Order inside a batch (spec §5.4): rows are written and committed, then the events are
//! published, and only then does the part's progress mark advance. A crash repeats the batch
//! with the same event ids, so no event is lost and a repeat is dropped downstream.
//!
//! With several storage parts (docs/storage-parts.md) a pass first brings every sealed part
//! that is online up to what its `state.json` says, oldest first, then reads the active part,
//! so the newest version of a message is the one written last. Only the active part, and only
//! when it is online, is ever concluded to have lost a file.

use std::collections::{BTreeSet, HashMap};
use std::io;
use std::sync::{Arc, Mutex as StdMutex, PoisonError};
use std::time::Instant;

use server_common::bus::Bus;
use server_common::logging::{note, observe, skipped, trace_id};
use server_common::process;
use server_common::storage::FIRST_PART;
use server_db::partitions::PartitionCache;
use sqlx::PgPool;
use tokio::sync::{Mutex, MutexGuard, Notify};
use tokio_util::sync::CancellationToken;
use tracing::Span;

use crate::config::Config;
use crate::cursor::PartCursor;
use crate::directory::SharedDirectory;
use crate::error::Result;
use crate::parts::{self, PartRef, Site};
use crate::scan::{self, ChatSnapshot, PartFile};
use crate::store::progress::{self, ProgressRow};

mod sync;

/// A basic group's marked id is `-id`; channels and supergroups start below this.
const CHANNEL_ID_FLOOR: i64 = -1_000_000_000_000;

enum Plan {
    UpToDate,
    Read {
        cursor: PartCursor,
        base_records: u64,
        /// The part is read from its start although rows of an earlier read may exist.
        rewrite: bool,
        /// A progress row existed before this read.
        existed: bool,
    },
}

enum PartResult {
    Interrupted,
    Done {
        changed: bool,
        events: usize,
        dropped: i64,
    },
}

pub(crate) enum ChatOutcome {
    Done {
        changed: bool,
        events: usize,
        dropped: i64,
    },
    Postponed,
    Interrupted,
}

/// What a chat sync may conclude from the part it reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Mode {
    /// The part the archive is written to: its chats are the truth about names, and a part
    /// file that vanished from it was trimmed.
    Active,
    /// A part that is read only: nothing is dropped because something is missing from it, and
    /// the chat's name is not taken from it.
    Sealed,
}

fn chat_span(chat_id: i64, state_changed: bool) -> Span {
    if state_changed {
        process!("indexer.chat_sync", chat_id)
    } else {
        process!(debug, "indexer.chat_sync", chat_id)
    }
}

fn pass_span(any_changed: bool, sweep: bool) -> Span {
    if any_changed {
        process!("indexer.pass", sweep)
    } else {
        process!(debug, "indexer.pass", sweep)
    }
}

async fn observe_chat<F>(chat_id: i64, state_changed: bool, work: F) -> Result<ChatOutcome>
where
    F: std::future::Future<Output = Result<ChatOutcome>>,
{
    observe(chat_span(chat_id, state_changed), async {
        let outcome = work.await?;
        match &outcome {
            ChatOutcome::Done {
                changed: true,
                events,
                dropped,
            } => {
                note("events", *events);
                if *dropped > 0 {
                    note("dropped", *dropped);
                }
            }
            ChatOutcome::Done { .. } => skipped(),
            ChatOutcome::Postponed => {
                note("postponed", true);
                skipped();
            }
            ChatOutcome::Interrupted => note("interrupted", true),
        }
        Ok(outcome)
    })
    .await
}

pub(crate) struct Engine {
    pub(crate) pool: PgPool,
    pub(crate) bus: Bus,
    pub(crate) config: Config,
    pub(crate) site: Site,
    partitions: PartitionCache,
    directory: SharedDirectory,
    lock: Mutex<()>,
    wake: Notify,
    sealed_complete: StdMutex<BTreeSet<u32>>,
}

fn infer_kind(chat_id: i64) -> Option<String> {
    (chat_id < 0 && chat_id > CHANNEL_ID_FLOOR).then(|| "group".to_string())
}

fn plan_part(part: &PartFile, row: Option<&ProgressRow>, forced: bool) -> io::Result<Plan> {
    let fresh = |rewrite: bool, existed: bool| Plan::Read {
        cursor: PartCursor::start(&part.path),
        base_records: 0,
        rewrite,
        existed,
    };
    let Some(row) = row else {
        return Ok(fresh(false, false));
    };
    let Some(mark) = row.mark().filter(|_| !forced) else {
        return Ok(fresh(true, true));
    };
    match PartCursor::resume(&part.path, mark)? {
        None => Ok(fresh(true, true)),
        Some(_) if part.size == mark.offset => Ok(Plan::UpToDate),
        Some(cursor) => Ok(Plan::Read {
            cursor,
            base_records: u64::try_from(row.records_indexed).unwrap_or(0),
            rewrite: false,
            existed: true,
        }),
    }
}

impl Engine {
    pub(crate) fn new(pool: PgPool, bus: Bus, config: Config, site: Site) -> Self {
        Self {
            pool,
            bus,
            config,
            site,
            partitions: PartitionCache::default(),
            directory: SharedDirectory::default(),
            lock: Mutex::new(()),
            wake: Notify::new(),
            sealed_complete: StdMutex::new(BTreeSet::new()),
        }
    }

    /// Held while a chat is synced; reset operations take it so that they never race the
    /// progress writes of a batch in flight.
    pub(crate) async fn exclusive(&self) -> MutexGuard<'_, ()> {
        self.lock.lock().await
    }

    /// Asks the poller to run a pass now.
    pub(crate) fn wake(&self) {
        self.wake.notify_one();
    }

    /// The sealed parts are looked at again at the next pass, whether or not they were found
    /// complete before: a reindex has reset their progress.
    pub(crate) fn forget_sealed(&self) {
        self.sealed_complete
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clear();
    }

    fn sealed_is_complete(&self, number: u32) -> bool {
        self.sealed_complete
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .contains(&number)
    }

    fn mark_sealed_complete(&self, number: u32) {
        self.sealed_complete
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(number);
    }

    /// Passes every poll interval until `cancel` fires; every `sweep` interval (and at
    /// start) every chat is looked at whether or not its state changed.
    pub(crate) async fn run(self: Arc<Self>, cancel: CancellationToken) {
        let mut last_sweep: Option<Instant> = None;
        while !cancel.is_cancelled() {
            let sweep = last_sweep.is_none_or(|at| at.elapsed() >= self.config.sweep);
            match trace_id::scope(trace_id::current_or_new(), self.pass(sweep, &cancel)).await {
                Ok(()) => {
                    if sweep {
                        last_sweep = Some(Instant::now());
                    }
                }
                Err(error) => tracing::warn!(%error, "an indexing pass failed; trying again"),
            }
            tokio::select! {
                () = cancel.cancelled() => break,
                () = self.wake.notified() => {}
                () = tokio::time::sleep(self.config.poll) => {}
            }
        }
        tracing::info!("indexing loop stopped");
    }

    /// The registry is read at every pass. One that cannot be read ends the pass with an
    /// error: nothing is read, nothing is dropped, and the next pass tries again.
    pub(crate) async fn pass(&self, force: bool, cancel: &CancellationToken) -> Result<()> {
        let site = self.site.clone();
        let layout = tokio::task::spawn_blocking(move || {
            site.storage().map(|storage| parts::layout(&storage))
        })
        .await??;
        if !layout.offline.is_empty() || !layout.skipped.is_empty() {
            tracing::debug!(offline = ?layout.offline, skipped = ?layout.skipped, "parts that are not read");
        }
        if force {
            self.forget_sealed();
        }
        for part in &layout.sealed {
            if cancel.is_cancelled() {
                return Ok(());
            }
            if let Err(error) = self.sync_sealed(part, cancel).await {
                tracing::warn!(part = part.number, %error, "a sealed part could not be read; it will be tried again");
            }
        }
        let Some(active) = layout.active else {
            tracing::warn!(
                part = layout.active_number,
                "the part the archive is written to is not online; nothing is read there and nothing is dropped"
            );
            return Ok(());
        };
        self.sync_active(&active, force, cancel).await
    }

    async fn sync_active(
        &self,
        active: &PartRef,
        force: bool,
        cancel: &CancellationToken,
    ) -> Result<()> {
        let root = active.root.clone();
        let mut scanned = observe(process!(debug, "indexer.scan"), async {
            let scanned = tokio::task::spawn_blocking(move || scan::scan(&root)).await??;
            note("chats", scanned.chats.len());
            note("unreadable", scanned.unreadable);
            Ok::<_, crate::error::IndexError>(scanned)
        })
        .await?;
        if active.number > FIRST_PART {
            for chat in &mut scanned.chats {
                chat.state_hash = format!("p{}:{}", active.number, chat.state_hash);
            }
        }
        let hashes = progress::state_hashes(&self.pool).await?;
        let any_changed = scanned
            .chats
            .iter()
            .any(|snapshot| hashes.get(&snapshot.state.chat_id) != Some(&snapshot.state_hash));
        observe(
            pass_span(any_changed, force),
            self.sync_changed(scanned.chats, active, &hashes, force, cancel),
        )
        .await
    }

    async fn sync_changed(
        &self,
        chats: Vec<ChatSnapshot>,
        active: &PartRef,
        hashes: &HashMap<i64, String>,
        force: bool,
        cancel: &CancellationToken,
    ) -> Result<()> {
        let mut looked_at = 0_usize;
        let mut indexed = 0_usize;
        let mut failed = 0_usize;
        for snapshot in chats {
            if cancel.is_cancelled() {
                break;
            }
            let chat_id = snapshot.state.chat_id;
            let state_changed = hashes.get(&chat_id) != Some(&snapshot.state_hash);
            if !force && !state_changed {
                continue;
            }
            looked_at += 1;
            let _guard = self.lock.lock().await;
            let outcome = observe_chat(
                chat_id,
                state_changed,
                self.sync_chat(&snapshot, active, Mode::Active, cancel),
            )
            .await;
            match outcome {
                Ok(ChatOutcome::Done { changed, .. }) => {
                    indexed += usize::from(changed);
                    let saved = progress::save_state(
                        &self.pool,
                        chat_id,
                        &snapshot.folder_name,
                        &snapshot.state_hash,
                        scan::chunks_json(&snapshot.state),
                    )
                    .await;
                    if let Err(error) = saved {
                        tracing::warn!(chat_id, %error, "could not record the archive state");
                    }
                }
                Ok(ChatOutcome::Postponed) => {}
                Ok(ChatOutcome::Interrupted) => break,
                Err(error) => {
                    failed += 1;
                    tracing::warn!(chat_id, %error, "a chat could not be indexed; it will be tried again");
                }
            }
        }
        note("chats", looked_at);
        note("indexed", indexed);
        if failed > 0 {
            note("failed", failed);
        } else if indexed == 0 {
            skipped();
        }
        Ok(())
    }

    /// Brings a sealed part up to what its `state.json` says, once: a part found complete is
    /// not looked at again until a reindex or a sweep forgets it. Nothing in a sealed part is
    /// ever concluded to be gone, and its chats do not rename the chat.
    async fn sync_sealed(&self, part: &PartRef, cancel: &CancellationToken) -> Result<()> {
        if self.sealed_is_complete(part.number) {
            return Ok(());
        }
        observe(
            process!(debug, "indexer.sealed_check", part = part.number),
            async {
                let root = part.root.clone();
                let scanned = tokio::task::spawn_blocking(move || scan::scan(&root)).await??;
                let mut recorded = progress::load_all(&self.pool).await?;
                let (mut pending, mut incomplete) = (0_usize, scanned.unreadable);
                for snapshot in &scanned.chats {
                    if cancel.is_cancelled() {
                        return Ok(());
                    }
                    let chat_id = snapshot.state.chat_id;
                    let own = parts::own_rows(
                        recorded.remove(&chat_id).unwrap_or_default(),
                        part.number,
                    );
                    if !parts::sealed_pending(&snapshot.state, &own) {
                        continue;
                    }
                    pending += 1;
                    let _guard = self.lock.lock().await;
                    let outcome = observe_chat(
                        chat_id,
                        true,
                        self.sync_chat(snapshot, part, Mode::Sealed, cancel),
                    )
                    .await;
                    match outcome {
                        Ok(ChatOutcome::Done { .. }) => {}
                        Ok(ChatOutcome::Postponed) => incomplete += 1,
                        Ok(ChatOutcome::Interrupted) => return Ok(()),
                        Err(error) => {
                            incomplete += 1;
                            tracing::warn!(chat_id, part = part.number, %error, "a chat of a sealed part could not be indexed; it will be tried again");
                        }
                    }
                }
                note("pending", pending);
                if incomplete == 0 {
                    self.mark_sealed_complete(part.number);
                }
                if pending == 0 {
                    skipped();
                }
                Ok::<_, crate::error::IndexError>(())
            },
        )
        .await
    }
}

#[cfg(test)]
mod tests;

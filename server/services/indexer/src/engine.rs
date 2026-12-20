//! The indexing engine: one pass looks at every chat whose `state.json` changed, reads the
//! new lines of its parts, and moves them into Postgres and onto the bus.
//!
//! Order inside a batch (spec §5.4): rows are written and committed, then the events are
//! published, and only then does the part's progress mark advance. A crash repeats the batch
//! with the same event ids, so no event is lost and a repeat is dropped downstream.

use std::collections::{HashMap, HashSet};
use std::io;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use homedeck_chats::UtcSeconds;
use server_common::bus::Bus;
use server_common::logging::{note, observe, skipped, trace_id};
use server_common::process;
use server_db::chats::{self, ArchiveChat};
use server_db::partitions::PartitionCache;
use sqlx::PgPool;
use tokio::sync::{Mutex, MutexGuard, Notify};
use tokio_util::sync::CancellationToken;
use tracing::Span;

use crate::batch;
use crate::config::Config;
use crate::cursor::PartCursor;
use crate::directory::SharedDirectory;
use crate::error::Result;
use crate::events;
use crate::prepare::{self, Source};
use crate::scan::{self, ChatSnapshot, Listing, PartFile, month_of};
use crate::store::progress::{self, ProgressRow};
use crate::store::prune;

const COUNTER_EVERY_BATCHES: u32 = 40;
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
    pub(crate) root: PathBuf,
    partitions: PartitionCache,
    directory: SharedDirectory,
    lock: Mutex<()>,
    wake: Notify,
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
    pub(crate) fn new(pool: PgPool, bus: Bus, config: Config, root: PathBuf) -> Self {
        Self {
            pool,
            bus,
            config,
            root,
            partitions: PartitionCache::default(),
            directory: SharedDirectory::default(),
            lock: Mutex::new(()),
            wake: Notify::new(),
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

    pub(crate) async fn pass(&self, force: bool, cancel: &CancellationToken) -> Result<()> {
        if !self.root.is_dir() {
            tracing::warn!("the archive folder is not there; nothing to index");
            return Ok(());
        }
        let root = self.root.clone();
        let scanned = observe(process!(debug, "indexer.scan"), async {
            let scanned = tokio::task::spawn_blocking(move || scan::scan(&root)).await??;
            note("chats", scanned.chats.len());
            note("unreadable", scanned.unreadable);
            Ok::<_, crate::error::IndexError>(scanned)
        })
        .await?;
        let hashes = progress::state_hashes(&self.pool).await?;
        let any_changed = scanned
            .chats
            .iter()
            .any(|snapshot| hashes.get(&snapshot.state.chat_id) != Some(&snapshot.state_hash));
        observe(
            pass_span(any_changed, force),
            self.sync_changed(scanned.chats, &hashes, force, cancel),
        )
        .await
    }

    async fn sync_changed(
        &self,
        chats: Vec<ChatSnapshot>,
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
            let outcome =
                observe_chat(chat_id, state_changed, self.sync_chat(&snapshot, cancel)).await;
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

    async fn sync_chat(
        &self,
        snapshot: &ChatSnapshot,
        cancel: &CancellationToken,
    ) -> Result<ChatOutcome> {
        let chat_id = snapshot.state.chat_id;
        let state = &snapshot.state;
        chats::upsert_from_archive(
            &self.pool,
            &ArchiveChat {
                chat_id,
                title: Some(state.title.clone()).filter(|title| !title.trim().is_empty()),
                username: state.username.clone().filter(|name| !name.is_empty()),
                kind: infer_kind(chat_id),
                folder: snapshot.folder_name.clone(),
            },
        )
        .await?;
        self.directory.refresh(&self.pool).await?;

        let folder = snapshot.folder.clone();
        let listing = tokio::task::spawn_blocking(move || scan::list_parts(&folder)).await??;
        let Listing::Ready(parts) = listing else {
            return Ok(ChatOutcome::Postponed);
        };
        let progress_rows = progress::load(&self.pool, chat_id).await?;
        let listed: HashSet<&str> = parts.iter().map(|part| part.name.as_str()).collect();
        let gone: Vec<&ProgressRow> = progress_rows
            .iter()
            .filter(|row| !listed.contains(row.part.as_str()))
            .collect();
        let gone_keys: Vec<String> = gone
            .iter()
            .map(|row| row.part.trim_end_matches(".jsonl").to_string())
            .collect();
        if gone_keys.iter().any(|key| state.chunks.contains_key(key)) {
            return Ok(ChatOutcome::Postponed);
        }
        let gone_names: Vec<String> = gone.iter().map(|row| row.part.clone()).collect();
        let gone_months: HashSet<&str> = gone_names
            .iter()
            .filter_map(|name| month_of(name))
            .collect();
        let forced: HashSet<String> = parts
            .iter()
            .filter(|part| month_of(&part.name).is_some_and(|month| gone_months.contains(month)))
            .map(|part| part.name.clone())
            .collect();
        if !forced.is_empty() {
            progress::reset_parts(&self.pool, chat_id, forced.iter().cloned().collect()).await?;
        }

        let by_name: HashMap<&str, &ProgressRow> = progress_rows
            .iter()
            .map(|row| (row.part.as_str(), row))
            .collect();
        let mut changed = false;
        let mut events = 0_usize;
        let mut dropped = 0_i64;
        for part in &parts {
            if cancel.is_cancelled() {
                return Ok(ChatOutcome::Interrupted);
            }
            let row = by_name.get(part.name.as_str()).map(|row| (*row).clone());
            let is_forced = forced.contains(&part.name);
            let part_for_plan = part.clone();
            let plan = tokio::task::spawn_blocking(move || {
                plan_part(&part_for_plan, row.as_ref(), is_forced)
            })
            .await??;
            let read = match plan {
                Plan::UpToDate => PartResult::Done {
                    changed: false,
                    events: 0,
                    dropped: 0,
                },
                plan => {
                    let span = process!(debug, "indexer.part_read", part = %part.key);
                    observe(span, self.read_part(snapshot, part, plan, cancel)).await?
                }
            };
            match read {
                PartResult::Interrupted => return Ok(ChatOutcome::Interrupted),
                PartResult::Done {
                    changed: part_changed,
                    events: part_events,
                    dropped: part_dropped,
                } => {
                    changed |= part_changed;
                    events += part_events;
                    dropped += part_dropped;
                }
            }
        }

        if !gone_names.is_empty() {
            let span = process!(debug, "indexer.forget_parts", parts = gone_names.len());
            dropped += observe(
                span,
                self.forget_parts(chat_id, gone_keys, gone_names, &listed),
            )
            .await?;
            changed = true;
        }
        if changed {
            chats::refresh_counters(&self.pool, chat_id).await?;
        }
        Ok(ChatOutcome::Done {
            changed,
            events,
            dropped,
        })
    }

    /// Drops what parts that left the archive (a trim) held; a month with no part left loses
    /// every row dated in it.
    async fn forget_parts(
        &self,
        chat_id: i64,
        keys: Vec<String>,
        names: Vec<String>,
        listed: &HashSet<&str>,
    ) -> Result<i64> {
        let listed_months: HashSet<&str> =
            listed.iter().filter_map(|name| month_of(name)).collect();
        let mut tx = self.pool.begin().await?;
        let dropped = prune::drop_parts(&mut tx, chat_id, keys).await?;
        let mut months: HashSet<&str> = names.iter().filter_map(|name| month_of(name)).collect();
        months.retain(|month| !listed_months.contains(month));
        let mut dropped_months = 0;
        for month in months {
            if let Some(start) = UtcSeconds::month_start(month) {
                dropped_months += prune::drop_month(&mut tx, chat_id, start.0).await?;
            }
        }
        tx.commit().await?;
        progress::delete_parts(&self.pool, chat_id, names).await?;
        note("dropped", dropped);
        note("dropped_months", dropped_months);
        Ok(dropped + dropped_months)
    }

    async fn read_part(
        &self,
        snapshot: &ChatSnapshot,
        part: &PartFile,
        plan: Plan,
        cancel: &CancellationToken,
    ) -> Result<PartResult> {
        let Plan::Read {
            mut cursor,
            base_records,
            rewrite,
            existed,
        } = plan
        else {
            return Ok(PartResult::Done {
                changed: false,
                events: 0,
                dropped: 0,
            });
        };
        let chat_id = snapshot.state.chat_id;
        let mut dropped = 0;
        if rewrite && existed {
            let path = part.path.clone();
            let ids = tokio::task::spawn_blocking(move || prepare::message_ids(&path)).await??;
            let mut tx = self.pool.begin().await?;
            dropped = prune::drop_unlisted(&mut tx, chat_id, &part.key, ids).await?;
            tx.commit().await?;
            note("dropped", dropped);
        }
        let mut records = base_records;
        let mut wrote = false;
        let mut batches = 0u32;
        let mut events = 0_usize;
        loop {
            if cancel.is_cancelled() {
                note("interrupted", true);
                return Ok(PartResult::Interrupted);
            }
            let max = self.config.batch_records;
            let (back, lines) = tokio::task::spawn_blocking(move || {
                let lines = cursor.read_lines(max);
                (cursor, lines)
            })
            .await?;
            cursor = back;
            let lines = lines?;
            if lines.is_empty() {
                break;
            }
            let source = Source {
                root: self.root.clone(),
                folder: snapshot.folder_name.clone(),
                part_key: part.key.clone(),
                directory: self.directory.snapshot(),
            };
            let prepared =
                tokio::task::spawn_blocking(move || prepare::prepare(&lines, &source)).await?;
            records += prepared.records;
            if prepared.unreadable_lines > 0 || prepared.missing_files > 0 {
                tracing::debug!(
                    chat_id,
                    part = %part.key,
                    unreadable = prepared.unreadable_lines,
                    missing_files = prepared.missing_files,
                    "lines or files skipped"
                );
            }
            let span = process!(trace, "indexer.batch", batch = batches + 1);
            let count = observe(span, async {
                let pending = batch::apply(
                    &self.pool,
                    &self.partitions,
                    self.bus.source(),
                    chat_id,
                    prepared,
                )
                .await?;
                let count = pending.len();
                events::publish_all(&self.bus, pending, self.config.publish_concurrency).await?;
                progress::save(&self.pool, chat_id, &part.name, cursor.mark(), records).await?;
                note("events", count);
                Ok::<_, crate::error::IndexError>(count)
            })
            .await?;
            wrote = true;
            batches += 1;
            events += count;
            if batches.is_multiple_of(COUNTER_EVERY_BATCHES) {
                chats::refresh_counters(&self.pool, chat_id).await?;
            }
        }
        if !wrote && (!existed || rewrite) {
            progress::save(&self.pool, chat_id, &part.name, cursor.mark(), records).await?;
        }
        note("batches", batches);
        note("events", events);
        note("records", records);
        Ok(PartResult::Done {
            changed: wrote || dropped > 0,
            events,
            dropped,
        })
    }
}

#[cfg(test)]
mod tests;

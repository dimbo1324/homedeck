//! One chat of one part: list its files, decide for each what to read, read it in batches.
//!
//! A part's progress rows and database keys carry its number (`p2:2026-12_001.jsonl`,
//! `p2:2026-12_001`); inside this module the files keep their plain names and the number is
//! put in front only where a name leaves for the database or the bus.

use std::collections::{HashMap, HashSet};

use homedeck_chats::UtcSeconds;
use server_common::logging::{note, observe};
use server_common::process;
use server_common::storage::part_key;
use server_db::chats::{self, ArchiveChat};

use super::{ChatOutcome, Engine, Mode, PartResult, Plan, infer_kind, plan_part};
use crate::batch;
use crate::error::Result;
use crate::events;
use crate::parts::{self, PartRef};
use crate::prepare::{self, Source};
use crate::scan::{self, ChatSnapshot, Listing, PartFile, month_of};
use crate::store::progress::{self, ProgressRow};
use crate::store::prune;
use tokio_util::sync::CancellationToken;

const COUNTER_EVERY_BATCHES: u32 = 40;

impl Engine {
    pub(super) async fn sync_chat(
        &self,
        snapshot: &ChatSnapshot,
        at: &PartRef,
        mode: Mode,
        cancel: &CancellationToken,
    ) -> Result<ChatOutcome> {
        let chat_id = snapshot.state.chat_id;
        let state = &snapshot.state;
        if mode == Mode::Active {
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
        }
        self.directory.refresh(&self.pool).await?;

        let folder = snapshot.folder.clone();
        let listing = tokio::task::spawn_blocking(move || scan::list_parts(&folder)).await??;
        let Listing::Ready(files) = listing else {
            return Ok(ChatOutcome::Postponed);
        };
        let progress_rows = parts::own_rows(progress::load(&self.pool, chat_id).await?, at.number);
        let listed: HashSet<&str> = files.iter().map(|part| part.name.as_str()).collect();
        let gone: Vec<&ProgressRow> = if mode == Mode::Active {
            progress_rows
                .iter()
                .filter(|row| !listed.contains(row.part.as_str()))
                .collect()
        } else {
            Vec::new()
        };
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
        let forced: HashSet<String> = files
            .iter()
            .filter(|part| month_of(&part.name).is_some_and(|month| gone_months.contains(month)))
            .map(|part| part.name.clone())
            .collect();
        if !forced.is_empty() {
            let tagged = forced
                .iter()
                .map(|name| part_key(at.number, name))
                .collect();
            progress::reset_parts(&self.pool, chat_id, tagged).await?;
        }

        let by_name: HashMap<&str, &ProgressRow> = progress_rows
            .iter()
            .map(|row| (row.part.as_str(), row))
            .collect();
        let mut changed = false;
        let mut events = 0_usize;
        let mut dropped = 0_i64;
        for part in &files {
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
                    let tagged = part_key(at.number, &part.key);
                    let span = process!(debug, "indexer.part_read", part = %tagged);
                    observe(span, self.read_part(snapshot, at, part, plan, cancel)).await?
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
                self.forget_parts(chat_id, at.number, gone_keys, gone_names, &listed),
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

    /// Drops what parts that left the active archive (a trim) held; a month with no part left
    /// loses the rows dated in it that this part owns. Only ever called for the active part,
    /// which is online. Whatever an older part still holds of those months is read again.
    async fn forget_parts(
        &self,
        chat_id: i64,
        number: u32,
        keys: Vec<String>,
        names: Vec<String>,
        listed: &HashSet<&str>,
    ) -> Result<i64> {
        let listed_months: HashSet<&str> =
            listed.iter().filter_map(|name| month_of(name)).collect();
        let mut tx = self.pool.begin().await?;
        let tagged_keys = keys.iter().map(|key| part_key(number, key)).collect();
        let dropped = prune::drop_parts(&mut tx, chat_id, tagged_keys).await?;
        let touched: Vec<String> = names
            .iter()
            .filter_map(|name| month_of(name))
            .collect::<HashSet<_>>()
            .into_iter()
            .map(str::to_string)
            .collect();
        let mut months: HashSet<&str> = names.iter().filter_map(|name| month_of(name)).collect();
        months.retain(|month| !listed_months.contains(month));
        let mut dropped_months = 0;
        for month in months {
            if let Some(start) = UtcSeconds::month_start(month) {
                dropped_months += prune::drop_month(&mut tx, chat_id, start.0, number).await?;
            }
        }
        let reset = prune::reset_other_parts(&mut tx, chat_id, number, touched).await?;
        tx.commit().await?;
        if reset > 0 {
            self.forget_sealed();
            note("other_parts_reset", reset);
        }
        let tagged_names = names.iter().map(|name| part_key(number, name)).collect();
        progress::delete_parts(&self.pool, chat_id, tagged_names).await?;
        note("dropped", dropped);
        note("dropped_months", dropped_months);
        Ok(dropped + dropped_months)
    }

    async fn read_part(
        &self,
        snapshot: &ChatSnapshot,
        at: &PartRef,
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
        let db_key = part_key(at.number, &part.key);
        let progress_name = part_key(at.number, &part.name);
        let mut dropped = 0;
        if rewrite && existed {
            let path = part.path.clone();
            let ids = tokio::task::spawn_blocking(move || prepare::message_ids(&path)).await??;
            let mut tx = self.pool.begin().await?;
            dropped = prune::drop_unlisted(&mut tx, chat_id, &db_key, ids).await?;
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
                root: at.root.clone(),
                part: at.number,
                folder: snapshot.folder_name.clone(),
                part_key: db_key.clone(),
                directory: self.directory.snapshot(),
            };
            let prepared =
                tokio::task::spawn_blocking(move || prepare::prepare(&lines, &source)).await?;
            records += prepared.records;
            if prepared.unreadable_lines > 0 || prepared.missing_files > 0 {
                tracing::debug!(
                    chat_id,
                    part = %db_key,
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
                progress::save(&self.pool, chat_id, &progress_name, cursor.mark(), records).await?;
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
            progress::save(&self.pool, chat_id, &progress_name, cursor.mark(), records).await?;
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

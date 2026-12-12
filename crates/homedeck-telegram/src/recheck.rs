//! The recheck of the last N days: what to compare, what to write, and when to ask for it.
//! `compute_recheck` writes nothing; run twice in a row, the second result is empty.

use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};

use homedeck_chats::layout::{list_parts, parse_part_name};
use homedeck_chats::reader::iter_records;
use homedeck_chats::record::{DETECTED_RECHECK, DeleteRecord, EditRecord};
use homedeck_chats::state::ChatState;
use homedeck_chats::{MediaInfo, MessageRecord, Record, UtcSeconds};
use jiff::Timestamp;
use jiff::civil::Date;
use jiff::tz::TimeZone;

use crate::clock::SECONDS_PER_DAY;
use crate::events::Level;
use crate::gateway::{MAX_PAGE, TelegramGateway};
use crate::halt::{Halt, HaltResult};
use crate::io::run_blocking;
use crate::worker::ChatWorker;

pub(crate) const STARTUP_STALE_AFTER: i64 = SECONDS_PER_DAY;

struct Known {
    text: String,
    media: Option<MediaInfo>,
    edit_date: Option<UtcSeconds>,
    deleted: bool,
}

#[derive(Debug, Default)]
pub(crate) struct RecheckOutcome {
    pub records: Vec<Record>,
    pub warning: Option<&'static str>,
}

fn comparable(media: &Option<MediaInfo>) -> Option<MediaInfo> {
    media.clone().map(|media| MediaInfo {
        file: None,
        ..media
    })
}

fn differs(known: &Known, message: &MessageRecord) -> bool {
    if let Some(edited) = message.edit_date
        && known.edit_date.is_none_or(|known| edited > known)
    {
        return true;
    }
    known.text != message.text || comparable(&known.media) != comparable(&message.media)
}

/// The current version of the wanted messages: the text as sent, edits applied in order,
/// deletions marked. `since` bounds what counts as inside the window; `ids` narrows to some.
fn fold_known(
    parts: &[PathBuf],
    floor: i64,
    ceiling: i64,
    since: UtcSeconds,
    ids: Option<&BTreeSet<i64>>,
) -> homedeck_chats::Result<HashMap<i64, Known>> {
    let wanted = |id: i64| floor <= id && id <= ceiling && ids.is_none_or(|ids| ids.contains(&id));
    let mut messages: HashMap<i64, Known> = HashMap::new();
    let mut edits: HashMap<i64, EditRecord> = HashMap::new();
    let mut deleted: BTreeSet<i64> = BTreeSet::new();
    for record in iter_records(parts) {
        match record? {
            Record::Message(message) if wanted(message.msg_id) && message.date >= since => {
                messages.insert(
                    message.msg_id,
                    Known {
                        text: message.text,
                        media: message.media,
                        edit_date: message.edit_date,
                        deleted: false,
                    },
                );
            }
            Record::Edit(edit) if wanted(edit.msg_id) && edit.edit_date >= since => {
                if edits
                    .get(&edit.msg_id)
                    .is_none_or(|current| edit.edit_date >= current.edit_date)
                {
                    edits.insert(edit.msg_id, edit);
                }
            }
            Record::Delete(delete) if delete.fetched_at >= since => {
                deleted.extend(delete.msg_ids.iter().copied().filter(|id| wanted(*id)));
            }
            _ => {}
        }
    }
    for (id, edit) in edits {
        if let Some(known) = messages.get_mut(&id)
            && known
                .edit_date
                .is_none_or(|current| edit.edit_date >= current)
        {
            known.text = edit.text;
            known.media = edit.media;
            known.edit_date = Some(edit.edit_date);
        }
    }
    for id in deleted {
        if let Some(known) = messages.get_mut(&id) {
            known.deleted = true;
        }
    }
    Ok(messages)
}

fn window_parts(folder: &Path, since: UtcSeconds) -> homedeck_chats::Result<Vec<PathBuf>> {
    let first = since.month_key();
    Ok(list_parts(folder)?
        .into_iter()
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .and_then(parse_part_name)
                .is_some_and(|(month, _)| month >= first.as_str())
        })
        .collect())
}

fn parts_holding(folder: &Path, state: &ChatState, ids: &BTreeSet<i64>) -> Vec<PathBuf> {
    state
        .chunks
        .iter()
        .filter(|(_, info)| {
            ids.iter()
                .any(|id| info.first_id <= *id && *id <= info.last_id)
        })
        .map(|(key, _)| folder.join(format!("{key}.jsonl")))
        .filter(|path| path.is_file())
        .collect()
}

impl<G: TelegramGateway + 'static> ChatWorker<G> {
    pub(crate) async fn compute_recheck(
        &self,
        state: &ChatState,
        days: u32,
        track_edits: bool,
        track_deletes: bool,
    ) -> HaltResult<RecheckOutcome> {
        if state.last_id <= state.floor_id {
            return Ok(RecheckOutcome::default());
        }
        let now = self.now();
        let since = UtcSeconds(now.0 - i64::from(days) * SECONDS_PER_DAY);
        let (floor, ceiling) = (state.floor_id, state.last_id);
        let folder = self.store.resolve_folder()?;
        let known = run_blocking(self.env.io, move || {
            let parts = window_parts(&folder, since)?;
            fold_known(&parts, floor, ceiling, since, None)
        })
        .await??;

        let window = self.fetch_window(state, since).await?;
        let mut result: Vec<Record> = Vec::new();
        let mut seen: BTreeSet<i64> = BTreeSet::new();
        for message in window.into_iter().rev() {
            if message.msg_id < floor {
                continue;
            }
            seen.insert(message.msg_id);
            match known.get(&message.msg_id) {
                None => {
                    if message.msg_id > floor {
                        result.push(Record::Message(message));
                    }
                }
                Some(current) if track_edits && !current.deleted && differs(current, &message) => {
                    result.push(Record::Edit(EditRecord {
                        chat_id: state.chat_id,
                        msg_id: message.msg_id,
                        edit_date: message.edit_date.unwrap_or(now),
                        fetched_at: now,
                        text: message.text,
                        media: message.media,
                        detected_by: DETECTED_RECHECK.to_string(),
                    }));
                }
                Some(_) => {}
            }
        }

        let mut warning = None;
        if track_deletes {
            let candidates: Vec<i64> = known
                .iter()
                .filter(|(id, known)| !known.deleted && !seen.contains(id))
                .map(|(id, _)| *id)
                .collect();
            // A window may come back short for other reasons than a deletion, so every id that
            // is not in it is asked for by name before it is written down as deleted.
            let missing = match self.verify_gone(&candidates).await {
                Ok(gone) => gone,
                Err(Halt::Stop) => return Err(Halt::Stop),
                Err(Halt::Refetch) => return Err(Halt::Refetch),
                Err(_) => {
                    warning = Some("recheck_verification_failed");
                    self.log(
                        Level::Warning,
                        "messages missing from the window could not be verified; no deletion written",
                    );
                    Vec::new()
                }
            };
            if !missing.is_empty() {
                result.push(Record::Delete(DeleteRecord {
                    chat_id: state.chat_id,
                    msg_ids: missing,
                    fetched_at: now,
                    detected_by: DETECTED_RECHECK.to_string(),
                }));
            }
        }
        result.sort_by_key(Record::sort_id);
        Ok(RecheckOutcome {
            records: result,
            warning,
        })
    }

    /// Newest first: the messages dated `since` or later and not above `last_id`.
    async fn fetch_window(
        &self,
        state: &ChatState,
        since: UtcSeconds,
    ) -> HaltResult<Vec<MessageRecord>> {
        let page_size = self.env.settings.backfill.batch_size.min(MAX_PAGE);
        let min_id = (state.floor_id - 1).max(0);
        let mut before = Some(state.last_id + 1);
        let mut window = Vec::new();
        loop {
            let page = self
                .call(async || {
                    self.env
                        .gateway
                        .history_before(self.chat.chat_id, before, min_id, page_size)
                        .await
                })
                .await?;
            let Some(oldest) = page.last().map(|record| record.msg_id) else {
                return Ok(window);
            };
            let reached = page.iter().any(|record| record.date < since);
            window.extend(page.into_iter().filter(|record| record.date >= since));
            if reached {
                return Ok(window);
            }
            before = Some(oldest);
            self.nap(self.env.pause_between_requests()).await?;
        }
    }

    /// The ids among `ids` that Telegram does not have any more.
    async fn verify_gone(&self, ids: &[i64]) -> HaltResult<Vec<i64>> {
        let mut gone = Vec::new();
        for batch in ids.chunks(MAX_PAGE) {
            let found = self
                .call(async || {
                    self.env
                        .gateway
                        .messages_by_id(self.chat.chat_id, batch)
                        .await
                })
                .await?;
            gone.extend(
                batch
                    .iter()
                    .zip(found)
                    .filter(|(_, message)| message.is_none())
                    .map(|(id, _)| *id),
            );
            self.nap(self.env.pause_between_requests()).await?;
        }
        gone.sort_unstable();
        Ok(gone)
    }

    pub(crate) async fn do_recheck(&self) -> HaltResult<()> {
        let days = self
            .recheck_days
            .take()
            .unwrap_or(self.env.settings.recheck.days);
        self.recheck_requested.set(false);
        self.flush().await?;
        let state = self.store.require()?;
        let events = &self.env.settings.events;
        let outcome = self
            .compute_recheck(&state, days, events.track_edits, events.track_deletes)
            .await?;
        self.touch();
        let _guard = self.lock.lock().await;
        let mut state = self.store.require()?;
        state.last_recheck_at = Some(self.now());
        let records: Vec<Record> = outcome
            .records
            .into_iter()
            .filter(|record| !matches!(record, Record::Message(message) if message.msg_id <= state.floor_id))
            .collect();
        let count = records.len();
        let ids: Vec<i64> = records
            .iter()
            .filter_map(|record| {
                if let Record::Message(message) = record {
                    Some(message.msg_id)
                } else {
                    None
                }
            })
            .collect();
        let written = self.store.write_live(&state, records).await?;
        let saved = if written == state {
            self.store.save(&state)?
        } else {
            written
        };
        self.recent.borrow_mut().add(ids);
        self.adopt(saved);
        if let Some(warning) = outcome.warning {
            *self.error.borrow_mut() = Some(warning.to_string());
        }
        self.log(Level::Info, format!("recheck wrote {count} records"));
        Ok(())
    }

    /// After a full buffer lost track of edits and deletions (A3): asks Telegram about
    /// exactly those messages and writes what changed.
    pub(crate) async fn verify_affected(&self) -> HaltResult<()> {
        let ids = self.buffer.borrow().affected.peek();
        if ids.is_empty() {
            return Ok(());
        }
        let state = self.store.require()?;
        let wanted: BTreeSet<i64> = ids.iter().copied().collect();
        let folder = self.store.resolve_folder()?;
        let (floor, ceiling) = (state.floor_id, state.last_id);
        let parts = parts_holding(&folder, &state, &wanted);
        let lookup = wanted.clone();
        let known = run_blocking(self.env.io, move || {
            fold_known(&parts, floor, ceiling, UtcSeconds(i64::MIN), Some(&lookup))
        })
        .await??;
        let now = self.now();
        let mut records: Vec<Record> = Vec::new();
        for batch in ids.chunks(MAX_PAGE) {
            let found = self
                .call(async || {
                    self.env
                        .gateway
                        .messages_by_id(self.chat.chat_id, batch)
                        .await
                })
                .await?;
            for (id, message) in batch.iter().zip(found) {
                match (known.get(id), message) {
                    (Some(known), None) if !known.deleted => {
                        records.push(Record::Delete(DeleteRecord {
                            chat_id: state.chat_id,
                            msg_ids: vec![*id],
                            fetched_at: now,
                            detected_by: DETECTED_RECHECK.to_string(),
                        }))
                    }
                    (Some(known), Some(message)) if !known.deleted && differs(known, &message) => {
                        records.push(Record::Edit(EditRecord {
                            chat_id: state.chat_id,
                            msg_id: *id,
                            edit_date: message.edit_date.unwrap_or(now),
                            fetched_at: now,
                            text: message.text,
                            media: message.media,
                            detected_by: DETECTED_RECHECK.to_string(),
                        }));
                    }
                    (None, Some(message)) if *id > floor && *id <= ceiling => {
                        records.push(Record::Message(message))
                    }
                    _ => {}
                }
            }
            self.nap(self.env.pause_between_requests()).await?;
        }
        let _guard = self.lock.lock().await;
        let state = self.store.require()?;
        records.sort_by_key(Record::sort_id);
        let written = self.store.write_live(&state, records).await?;
        self.adopt(written);
        self.buffer.borrow_mut().affected.settle(&ids);
        Ok(())
    }
}

pub(crate) fn parse_daily_at(text: &str) -> Option<(i8, i8)> {
    let (hour, minute) = text.split_once(':')?;
    let (hour, minute): (i8, i8) = (hour.parse().ok()?, minute.parse().ok()?);
    ((0..24).contains(&hour) && (0..60).contains(&minute)).then_some((hour, minute))
}

pub(crate) fn zone_of(name: &str) -> Option<TimeZone> {
    if name.trim().is_empty() {
        return Some(TimeZone::system());
    }
    TimeZone::get(name.trim()).ok()
}

/// Seconds from `now` to the next local `HH:MM` in `zone`; always positive. The offset in
/// force on the target day is used, so a daylight-saving change between now and then does
/// not move the wall time.
pub(crate) fn seconds_until_next(daily_at: &str, now: UtcSeconds, zone: &TimeZone) -> Option<i64> {
    let (hour, minute) = parse_daily_at(daily_at)?;
    let local = Timestamp::from_second(now.0).ok()?.to_zoned(zone.clone());
    let at = |date: Date| -> Option<i64> {
        Some(
            date.at(hour, minute, 0, 0)
                .to_zoned(zone.clone())
                .ok()?
                .timestamp()
                .as_second(),
        )
    };
    let today = local.date();
    let mut target = at(today)?;
    if target <= now.0 {
        target = at(today.tomorrow().ok()?)?;
    }
    Some(target - now.0)
}

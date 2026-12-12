//! Live events between two flushes: the bounded buffer, the ids a full buffer could not hold,
//! and the pure mapping from events to records.

use std::collections::{BTreeSet, HashSet, VecDeque};

use homedeck_chats::record::{DETECTED_EVENT, DeleteRecord, EditRecord};
use homedeck_chats::{MessageRecord, Record, UtcSeconds};

use crate::gateway::ChatEvent;
use crate::settings::{EventsGroup, LiveGroup};

pub(crate) const MAX_PENDING_EVENTS: usize = 20_000;
pub(crate) const RECENT_IDS: usize = 10_000;
pub(crate) const MAX_AFFECTED_IDS: usize = 50_000;

/// The last ids this worker wrote, the oldest forgotten first.
pub(crate) struct RecentIds {
    capacity: usize,
    order: VecDeque<i64>,
    ids: HashSet<i64>,
}

impl RecentIds {
    pub(crate) fn new(capacity: usize) -> Self {
        Self {
            capacity,
            order: VecDeque::new(),
            ids: HashSet::new(),
        }
    }

    pub(crate) fn add(&mut self, ids: impl IntoIterator<Item = i64>) {
        for id in ids {
            if !self.ids.insert(id) {
                continue;
            }
            self.order.push_back(id);
            if self.order.len() > self.capacity
                && let Some(oldest) = self.order.pop_front()
            {
                self.ids.remove(&oldest);
            }
        }
    }

    pub(crate) fn contains(&self, id: i64) -> bool {
        self.ids.contains(&id)
    }
}

/// Messages whose edit or deletion a full buffer could not keep (defect A3). They are asked
/// for by id once the catch-up is done. If this set fills up too, only an honest "possible
/// loss since" remains.
pub(crate) struct AffectedIds {
    capacity: usize,
    ids: BTreeSet<i64>,
    overflowed_since: Option<UtcSeconds>,
}

impl AffectedIds {
    pub(crate) fn new(capacity: usize) -> Self {
        Self {
            capacity,
            ids: BTreeSet::new(),
            overflowed_since: None,
        }
    }

    pub(crate) fn note(&mut self, id: i64, now: UtcSeconds) {
        if self.ids.len() < self.capacity || self.ids.contains(&id) {
            self.ids.insert(id);
        } else if self.overflowed_since.is_none() {
            self.overflowed_since = Some(now);
        }
    }

    pub(crate) fn note_event(&mut self, event: &ChatEvent, now: UtcSeconds) {
        match event {
            ChatEvent::Edited(message) => self.note(message.msg_id, now),
            ChatEvent::Deleted { msg_ids, .. } => {
                for id in msg_ids {
                    self.note(*id, now);
                }
            }
            ChatEvent::New(_) | ChatEvent::Gap => {}
        }
    }

    pub(crate) fn overflowed_since(&self) -> Option<UtcSeconds> {
        self.overflowed_since
    }

    pub(crate) fn peek(&self) -> Vec<i64> {
        self.ids.iter().copied().collect()
    }

    pub(crate) fn settle(&mut self, done: &[i64]) {
        for id in done {
            self.ids.remove(id);
        }
    }
}

/// Records for a batch of events. A new message at or below `last_id` is kept unless this
/// worker wrote it recently: it may be a late delivery (Telegram fills update gaps out of
/// order); the writer still drops it if its month already holds the id.
pub(crate) fn events_to_records(
    events: &[ChatEvent],
    last_id: i64,
    floor_id: i64,
    track: &EventsGroup,
    chat_id: i64,
    now: UtcSeconds,
    recent: &RecentIds,
) -> Vec<Record> {
    let mut records = Vec::new();
    let mut seen = HashSet::new();
    for event in events {
        match event {
            ChatEvent::New(message) => {
                let id = message.msg_id;
                if id <= floor_id || seen.contains(&id) {
                    continue;
                }
                if id > last_id || !recent.contains(id) {
                    seen.insert(id);
                    records.push(Record::Message(message.clone()));
                }
            }
            ChatEvent::Edited(message) => {
                if track.track_edits && message.msg_id >= floor_id {
                    records.push(Record::Edit(EditRecord {
                        chat_id: message.chat_id,
                        msg_id: message.msg_id,
                        edit_date: message.edit_date.unwrap_or(message.fetched_at),
                        fetched_at: message.fetched_at,
                        text: message.text.clone(),
                        media: message.media.clone(),
                        detected_by: DETECTED_EVENT.to_string(),
                    }));
                }
            }
            ChatEvent::Deleted {
                chat_id: event_chat,
                msg_ids,
            } => {
                if track.track_deletes && *event_chat == Some(chat_id) {
                    let ids: Vec<i64> = msg_ids
                        .iter()
                        .copied()
                        .filter(|id| *id >= floor_id)
                        .collect();
                    if !ids.is_empty() {
                        records.push(Record::Delete(DeleteRecord {
                            chat_id,
                            msg_ids: ids,
                            fetched_at: now,
                            detected_by: DETECTED_EVENT.to_string(),
                        }));
                    }
                }
            }
            ChatEvent::Gap => {}
        }
    }
    records
}

/// Records to append, and messages at or below `last_id` to merge into their own month.
pub(crate) fn split_late(records: Vec<Record>, last_id: i64) -> (Vec<Record>, Vec<MessageRecord>) {
    let mut append = Vec::new();
    let mut late = Vec::new();
    for record in records {
        match record {
            Record::Message(message) if message.msg_id <= last_id => late.push(message),
            other => append.push(other),
        }
    }
    (append, late)
}

pub(crate) struct LiveBuffer {
    capacity: usize,
    events: Vec<ChatEvent>,
    first_at: Option<UtcSeconds>,
    dropped: u64,
    pub(crate) affected: AffectedIds,
}

impl LiveBuffer {
    pub(crate) fn new(capacity: usize, affected_capacity: usize) -> Self {
        Self {
            capacity,
            events: Vec::new(),
            first_at: None,
            dropped: 0,
            affected: AffectedIds::new(affected_capacity),
        }
    }

    pub(crate) fn len(&self) -> usize {
        self.events.len()
    }

    pub(crate) fn capacity(&self) -> usize {
        self.capacity
    }

    pub(crate) fn take(&mut self, event: ChatEvent, now: UtcSeconds) {
        if matches!(event, ChatEvent::Gap) {
            self.dropped += 1;
            return;
        }
        if self.events.len() >= self.capacity {
            self.note_dropped(&event, now);
            return;
        }
        if self.events.is_empty() {
            self.first_at = Some(now);
        }
        self.events.push(event);
    }

    /// An event that never reached the buffer (the queue in front of it was full).
    pub(crate) fn note_dropped(&mut self, event: &ChatEvent, now: UtcSeconds) {
        self.dropped += 1;
        self.affected.note_event(event, now);
    }

    pub(crate) fn take_dropped(&mut self) -> u64 {
        std::mem::take(&mut self.dropped)
    }

    pub(crate) fn deadline(&self, live: &LiveGroup) -> Option<UtcSeconds> {
        self.first_at.map(|first| {
            UtcSeconds(first.0 + i64::try_from(live.flush_every_seconds).unwrap_or(i64::MAX / 2))
        })
    }

    pub(crate) fn due(&self, now: UtcSeconds, live: &LiveGroup) -> bool {
        !self.events.is_empty()
            && (self.events.len() >= live.flush_every_messages
                || self.deadline(live).is_some_and(|deadline| now >= deadline))
    }

    pub(crate) fn pop_all(&mut self) -> Vec<ChatEvent> {
        self.first_at = None;
        std::mem::take(&mut self.events)
    }

    /// Puts back events whose write failed, ahead of newer ones; the oldest overflow is
    /// dropped and counted, its edits and deletions remembered.
    pub(crate) fn requeue(&mut self, events: Vec<ChatEvent>, now: UtcSeconds) {
        let mut merged = events;
        merged.append(&mut self.events);
        let excess = merged.len().saturating_sub(self.capacity);
        for event in merged.drain(..excess) {
            self.dropped += 1;
            self.affected.note_event(&event, now);
        }
        self.first_at = (!merged.is_empty()).then_some(now);
        self.events = merged;
    }
}

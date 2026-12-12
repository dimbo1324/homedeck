#![allow(dead_code, unreachable_pub)]

use std::fs;
use std::path::{Path, PathBuf};

use homedeck_chats::record::write::json_line_bytes;
use homedeck_chats::writer::FixedClock;
use homedeck_chats::{ChatState, DeleteRecord, MessageRecord, Record, UtcSeconds};

pub const CHAT: i64 = -1_001_000_000_001;
pub const NOW: UtcSeconds = UtcSeconds(1_796_100_000);

pub fn clock() -> FixedClock {
    FixedClock(NOW)
}

pub fn at(text: &str) -> UtcSeconds {
    UtcSeconds::parse(text).expect("a valid test date")
}

pub fn message(msg_id: i64, month_day: &str) -> MessageRecord {
    MessageRecord {
        chat_id: CHAT,
        msg_id,
        date: at(&format!("{month_day}T10:00:00Z")),
        fetched_at: at("2026-12-01T04:00:13Z"),
        text: format!("message number {msg_id}"),
        edit_date: None,
        sender_id: None,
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

pub fn delete(ids: &[i64]) -> Record {
    Record::Delete(DeleteRecord {
        chat_id: CHAT,
        msg_ids: ids.to_vec(),
        fetched_at: at("2026-11-20T10:00:00Z"),
        detected_by: "event".to_string(),
    })
}

pub fn line(record: &MessageRecord) -> Vec<u8> {
    json_line_bytes(&Record::Message(record.clone()))
}

pub fn new_state() -> ChatState {
    ChatState::new(CHAT, "Example Group", Some("example_group"), NOW)
}

pub fn month_lines(folder: &Path, month: &str) -> Vec<Vec<u8>> {
    let mut lines = Vec::new();
    for path in homedeck_chats::month_commit::month_parts(folder, month).expect("list") {
        for part in homedeck_chats::reader::read_part_lines(&path).expect("read") {
            lines.push(part.data);
        }
    }
    lines
}

pub fn leftovers(folder: &Path) -> Vec<String> {
    fs::read_dir(folder)
        .expect("folder")
        .map(|entry| {
            entry
                .expect("entry")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .filter(|name| {
            name.ends_with(".new") || name.ends_with(".tmp") || name.ends_with(".commit.json")
        })
        .collect()
}

pub fn part(folder: &Path, name: &str) -> PathBuf {
    folder.join(name)
}

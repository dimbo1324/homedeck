#![allow(dead_code)]

//! An invented archive written by the archive crate itself, and its index.

use std::path::{Path, PathBuf};

use homedeck_chats::layout::chat_folder_name;
use homedeck_chats::state::load_state;
use homedeck_chats::writer::{ChunkWriter, FixedClock};
use homedeck_chats::{
    ChatState, DeleteRecord, EditRecord, MediaInfo, MessageRecord, Record, UtcSeconds,
};
use homedeck_core::CancellationToken;
use homedeck_knowledge::index::{
    IndexBuilder, IndexReader, IndexWriter, Progress, SearchPage, SearchRequest,
};
use homedeck_knowledge::period::PeriodContext;

pub(crate) mod zipmaker;

pub(crate) const BANKS: i64 = -1_001_000_000_001;
pub(crate) const WINE: i64 = -1_001_000_000_002;
pub(crate) const THIRD: i64 = -1_001_000_000_003;
pub(crate) const NOW: &str = "2026-12-11T17:10:00Z";

pub(crate) fn at(text: &str) -> UtcSeconds {
    UtcSeconds::parse(text).expect("a date")
}

pub(crate) fn message(chat_id: i64, msg_id: i64, date: &str, text: &str) -> MessageRecord {
    MessageRecord {
        chat_id,
        msg_id,
        date: at(date),
        fetched_at: at(NOW),
        text: text.to_string(),
        edit_date: None,
        sender_id: Some(500 + msg_id % 3),
        sender_name: Some("Ana Example".to_string()),
        sender_username: Some("ana_example".to_string()),
        reply_to_msg_id: None,
        topic_id: None,
        grouped_id: None,
        forwarded: false,
        service: None,
        link: None,
        media: None,
    }
}

pub(crate) fn photo() -> MediaInfo {
    MediaInfo {
        kind: "photo".to_string(),
        ..MediaInfo::default()
    }
}

pub(crate) fn edit(chat_id: i64, msg_id: i64, date: &str, text: &str) -> Record {
    Record::Edit(EditRecord {
        chat_id,
        msg_id,
        edit_date: at(date),
        fetched_at: at(date),
        text: text.to_string(),
        media: None,
        detected_by: "event".to_string(),
    })
}

pub(crate) fn delete(chat_id: i64, msg_ids: &[i64], date: &str) -> Record {
    Record::Delete(DeleteRecord {
        chat_id,
        msg_ids: msg_ids.to_vec(),
        fetched_at: at(date),
        detected_by: "event".to_string(),
    })
}

pub(crate) struct Archive {
    home: tempfile::TempDir,
}

impl Archive {
    pub(crate) fn new() -> Self {
        Self {
            home: tempfile::tempdir().expect("home"),
        }
    }

    pub(crate) fn root(&self) -> PathBuf {
        self.home.path().join("archive")
    }

    pub(crate) fn index_path(&self) -> PathBuf {
        self.home.path().join("index/live.sqlite")
    }

    pub(crate) fn folder(&self, chat_id: i64) -> PathBuf {
        let slug = if chat_id == BANKS { "banks" } else { "wine" };
        self.root().join(chat_folder_name(slug, chat_id))
    }

    pub(crate) fn writer(&self, chat_id: i64, limit: u64) -> ChunkWriter<FixedClock> {
        ChunkWriter::new(self.folder(chat_id), limit, FixedClock(at(NOW)))
    }

    pub(crate) fn state(&self, chat_id: i64) -> ChatState {
        let (title, username) = if chat_id == BANKS {
            ("Banks of Uruguay", Some("banks_uy"))
        } else {
            ("Wine Club", None)
        };
        load_state(&self.folder(chat_id))
            .expect("readable")
            .unwrap_or_else(|| ChatState::new(chat_id, title, username, at(NOW)))
    }

    pub(crate) fn append(&self, chat_id: i64, records: &[Record]) {
        self.writer(chat_id, 1_000_000)
            .append(&self.state(chat_id), records)
            .expect("appended");
    }

    pub(crate) fn append_messages(&self, messages: &[MessageRecord]) {
        for chat_id in [BANKS, WINE] {
            let records: Vec<Record> = messages
                .iter()
                .filter(|message| message.chat_id == chat_id)
                .cloned()
                .map(Record::Message)
                .collect();
            if !records.is_empty() {
                self.append(chat_id, &records);
            }
        }
    }

    /// One whole pass; what each step reported.
    pub(crate) fn index(&self) -> Vec<Progress> {
        let mut writer = IndexWriter::open(&self.index_path(), &self.root()).expect("opened");
        pass(&mut writer, &self.root())
    }

    /// `(chat_id, msg_id) -> thread_id` for every message of the index.
    pub(crate) fn threads(&self) -> std::collections::BTreeMap<(i64, i64), Option<i64>> {
        let conn = rusqlite::Connection::open_with_flags(
            self.index_path(),
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
        )
        .expect("opened");
        let mut statement = conn
            .prepare("SELECT chat_id, msg_id, thread_id FROM messages")
            .expect("prepared");
        statement
            .query_map([], |row| Ok(((row.get(0)?, row.get(1)?), row.get(2)?)))
            .expect("queried")
            .collect::<Result<_, _>>()
            .expect("rows")
    }

    pub(crate) fn thread_of(&self, chat_id: i64, msg_id: i64) -> i64 {
        self.threads()[&(chat_id, msg_id)].expect("a thread")
    }

    pub(crate) fn reader(&self) -> IndexReader {
        IndexReader::open(&self.index_path()).expect("an index")
    }

    pub(crate) fn try_search(
        &self,
        request: &SearchRequest<'_>,
    ) -> homedeck_knowledge::Result<SearchPage> {
        self.reader().search(request, &context())
    }

    pub(crate) fn page(&self, text: &str) -> SearchPage {
        self.try_search(&SearchRequest::new(text))
            .unwrap_or_else(|error| panic!("{text}: {error}"))
    }

    /// The ids found, newest first.
    pub(crate) fn found(&self, text: &str) -> Vec<i64> {
        let page = self.page(text);
        assert_eq!(page.total as usize, page.hits.len(), "{text}");
        page.hits.iter().map(|hit| hit.msg_id).collect()
    }
}

pub(crate) fn pass(writer: &mut IndexWriter, root: &Path) -> Vec<Progress> {
    let mut steps = Vec::new();
    let finished = IndexBuilder::new(writer, root)
        .run_pass(at(NOW), &CancellationToken::new(), |step| steps.push(step))
        .expect("indexed");
    assert!(finished);
    steps
}

pub(crate) fn context() -> PeriodContext {
    PeriodContext::in_zone(at(NOW), "America/Montevideo").expect("a zone")
}

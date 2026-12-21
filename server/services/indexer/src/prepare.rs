//! Interpreting a batch of archive lines (level 0 of spec §6.3): language, hashes, links,
//! and the SHA-256 of every file the collector saved. CPU and file work only, so it runs on
//! a blocking thread; nothing here touches the database or the bus.

use std::collections::HashSet;
use std::fs::File;
use std::io::Read;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use homedeck_chats::record::{DeleteRecord, EditRecord, MediaSavedRecord, MessageRecord};
use homedeck_chats::{MediaInfo, Record};
use jiff::Timestamp;
use knowledge_core::{lang, simhash, text, urls};
use serde_json::{Map, Value};
use server_common::storage::media_path;
use sha2::{Digest, Sha256};

use crate::directory::ChatDirectory;
use crate::parse::{Extras, clean, parse_line};
use crate::rows::{
    Analysis, Batch, DeleteRow, EditRow, LinkRef, MediaMeta, MessageRow, SavedMedia,
};

const MAX_LINKS_PER_MESSAGE: usize = 50;
const HASH_BUFFER: usize = 64 * 1024;

/// Where a batch comes from; owned, so it can move to a blocking thread.
pub(crate) struct Source {
    /// The archive folder of the part being read.
    pub(crate) root: PathBuf,
    pub(crate) part: u32,
    pub(crate) folder: String,
    /// `messages.archive_part`: the key of the part file, with the part's number in front
    /// when it is not part 1.
    pub(crate) part_key: String,
    pub(crate) directory: Arc<ChatDirectory>,
}

fn stamp(seconds: i64) -> Option<Timestamp> {
    Timestamp::from_second(seconds).ok()
}

fn non_empty(text: &str) -> Option<String> {
    let cleaned = clean(text);
    (!cleaned.trim().is_empty()).then_some(cleaned)
}

fn analyze(text: Option<&str>) -> Analysis {
    let Some(text) = text else {
        return Analysis::default();
    };
    Analysis {
        lang: Some(lang::detect(text).code().to_string()),
        text_hash: text::text_hash(text),
        simhash: simhash::simhash64(text),
    }
}

fn links_of(text: Option<&str>, hidden: &[String], directory: &ChatDirectory) -> Vec<LinkRef> {
    let visible = text.map(urls::extract).unwrap_or_default();
    let mut seen = HashSet::new();
    let mut found = Vec::new();
    for raw in visible.iter().chain(hidden) {
        let Some(normalized) = urls::normalize(raw) else {
            continue;
        };
        let hash = urls::url_hash(&normalized);
        if !seen.insert(hash.clone()) {
            continue;
        }
        let internal = urls::tme_message(&normalized).and_then(|link| directory.resolve(&link));
        found.push(LinkRef {
            url: normalized,
            hash,
            internal,
        });
        if found.len() >= MAX_LINKS_PER_MESSAGE {
            break;
        }
    }
    found
}

fn media_json(media: &MediaInfo) -> Value {
    let mut fields = Map::new();
    fields.insert("type".to_string(), Value::from(clean(&media.kind)));
    let optional = [
        (
            "mime",
            media.mime.as_deref().map(|mime| Value::from(clean(mime))),
        ),
        ("size", media.size.map(Value::from)),
        ("duration", media.duration.map(Value::from)),
        ("width", media.width.map(Value::from)),
        ("height", media.height.map(Value::from)),
        (
            "file_name",
            media
                .file_name
                .as_deref()
                .map(|name| Value::from(clean(name))),
        ),
    ];
    for (key, value) in optional {
        if let Some(value) = value {
            fields.insert(key.to_string(), value);
        }
    }
    Value::Object(fields)
}

fn message_row(
    record: MessageRecord,
    extras: Extras,
    source: &Source,
) -> Option<(MessageRow, Option<MediaMeta>)> {
    let date = stamp(record.date.0)?;
    let text = non_empty(&record.text);
    let analysis = analyze(text.as_deref());
    let links = links_of(text.as_deref(), &extras.urls, &source.directory);
    let meta = record.media.as_ref().map(|media| MediaMeta {
        chat_id: record.chat_id,
        msg_id: record.msg_id,
        date,
        kind: clean(&media.kind),
        mime: media.mime.as_deref().map(clean),
        size: media.size,
        duration: media.duration.map(|seconds| seconds as f64),
    });
    let row = MessageRow {
        chat_id: record.chat_id,
        msg_id: record.msg_id,
        date,
        edit_date: record.edit_date.and_then(|at| stamp(at.0)),
        sender_id: record.sender_id,
        text,
        reply_to: record.reply_to_msg_id,
        topic_id: record.topic_id,
        grouped_id: record.grouped_id,
        forwarded: record.forwarded,
        service: record.service.as_deref().map(clean),
        link: record.link.as_deref().map(clean),
        media: record.media.as_ref().map(media_json),
        views: extras.views,
        forwards: extras.forwards,
        reactions: extras.reactions,
        reactions_total: extras.reactions_total,
        hidden_urls: (!extras.urls.is_empty()).then_some(extras.urls),
        analysis,
        archive_part: source.part_key.clone(),
        links,
        media_kind: meta.as_ref().map(|meta| meta.kind.clone()),
    };
    Some((row, meta))
}

fn edit_row(record: EditRecord, source: &Source) -> Option<EditRow> {
    let text = non_empty(&record.text);
    Some(EditRow {
        chat_id: record.chat_id,
        msg_id: record.msg_id,
        edit_date: stamp(record.edit_date.0)?,
        analysis: analyze(text.as_deref()),
        links: links_of(text.as_deref(), &[], &source.directory),
        text,
    })
}

fn delete_row(record: DeleteRecord) -> Option<DeleteRow> {
    Some(DeleteRow {
        chat_id: record.chat_id,
        msg_ids: record.msg_ids,
        deleted_at: stamp(record.fetched_at.0)?,
    })
}

/// Every `/`-separated part is a name: no empty part, no `.` (which `Path::components` would
/// silently drop) and no `..`.
fn plain_names(path: &str) -> bool {
    path.split('/')
        .all(|part| !part.is_empty() && part != "." && part != "..")
}

/// A path from the archive is data: it must be a relative path of plain names, and none of
/// the folders on the way, nor the file, may be a link (invariant I7).
fn safe_media_path(root: &Path, folder: &str, file: &str) -> Option<PathBuf> {
    if file.contains('\\') || file.contains('\0') || !plain_names(file) {
        return None;
    }
    let mut full = root.join(folder);
    for component in Path::new(file).components() {
        match component {
            Component::Normal(name) => full.push(name),
            _ => return None,
        }
        if std::fs::symlink_metadata(&full)
            .ok()?
            .file_type()
            .is_symlink()
        {
            return None;
        }
    }
    std::fs::symlink_metadata(&full)
        .ok()?
        .is_file()
        .then_some(full)
}

/// The SHA-256 and the size of a file, read in blocks: memory does not grow with the file.
fn hash_file(path: &Path) -> std::io::Result<(String, u64)> {
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; HASH_BUFFER];
    let mut size = 0u64;
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
        size += read as u64;
    }
    Ok((hex::encode(hasher.finalize()), size))
}

fn saved_media(record: &MediaSavedRecord, source: &Source) -> Option<SavedMedia> {
    let path = safe_media_path(&source.root, &source.folder, &record.file)?;
    let (sha256, size) = hash_file(&path).ok()?;
    Some(SavedMedia {
        chat_id: record.chat_id,
        msg_id: record.msg_id,
        file_path: media_path(source.part, &format!("{}/{}", source.folder, record.file)),
        sha256,
        size: i64::try_from(size).ok()?,
    })
}

pub(crate) fn prepare(lines: &[Vec<u8>], source: &Source) -> Batch {
    let mut batch = Batch::default();
    for line in lines {
        let Some(parsed) = parse_line(line) else {
            batch.unreadable_lines += 1;
            continue;
        };
        batch.records += 1;
        match parsed.record {
            Record::Message(record) => {
                if let Some((row, meta)) = message_row(record, parsed.extras, source) {
                    batch.messages.push(row);
                    batch.media_meta.extend(meta);
                } else {
                    batch.unreadable_lines += 1;
                }
            }
            Record::Edit(record) => match edit_row(record, source) {
                Some(row) => batch.edits.push(row),
                None => batch.unreadable_lines += 1,
            },
            Record::Delete(record) => match delete_row(record) {
                Some(row) => batch.deletes.push(row),
                None => batch.unreadable_lines += 1,
            },
            Record::MediaSaved(record) => match saved_media(&record, source) {
                Some(saved) => batch.saved.push(saved),
                None => batch.missing_files += 1,
            },
        }
    }
    batch
}

/// The ids of the messages a part holds, for noticing which rows a rewritten part dropped.
pub(crate) fn message_ids(path: &Path) -> std::io::Result<Vec<i64>> {
    let mut cursor = crate::cursor::PartCursor::start(path);
    let mut ids = Vec::new();
    loop {
        let lines = cursor.read_lines(5000)?;
        if lines.is_empty() {
            return Ok(ids);
        }
        for line in &lines {
            if let Some(parsed) = parse_line(line)
                && let Record::Message(message) = parsed.record
            {
                ids.push(message.msg_id);
            }
        }
    }
}

#[cfg(test)]
mod tests;

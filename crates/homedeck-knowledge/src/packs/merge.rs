use std::collections::BTreeMap;
use std::path::Path;

use homedeck_chats::layout::{
    chat_folder_name, find_chat_folder, iter_chat_folders, list_parts, parse_part_name,
};
use homedeck_chats::lock::ArchiveLock;
use homedeck_chats::reader::iter_part_records;
use homedeck_chats::record::Record;
use homedeck_chats::state::{ChatState, load_state, save_state};
use homedeck_chats::textnorm::slugify;
use homedeck_chats::time::next_month_key;
use homedeck_chats::writer::{ChunkWriter, FixedClock};
use homedeck_chats::{MessageRecord, UtcSeconds};

use super::verify::verify_pack;
use super::{ARCHIVE_DIR, PacksError, Result, read_manifest};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MergeReport {
    /// Records the live archive gained.
    pub added: u64,
    pub months: usize,
    /// Chats whose floor was lowered to the oldest message the pack brought back.
    pub floors_lowered: Vec<i64>,
}

/// Puts the messages of a pack back into the live archive.
///
/// Month by month, `merge_month` keeps every line the archive has byte for byte and adds only
/// the messages whose ids it does not know; an id the archive knows keeps the archive's
/// version. Edits and deletions recorded in the pack are not carried over. A floor that a
/// packing raised is lowered to the oldest message the pack holds, and only when the pack's
/// months adjoin what the chat has: with a gap in between, the floor stays where it is.
pub fn merge_back(
    lock: &ArchiveLock,
    pack_dir: &Path,
    max_chunk_bytes: u64,
    now: UtcSeconds,
) -> Result<MergeReport> {
    read_manifest(pack_dir)?;
    let verified = verify_pack(pack_dir)?;
    if !verified.is_clean() {
        return Err(PacksError::Mismatch {
            changed: verified.changed.len(),
            missing: verified.missing.len(),
            unlisted: verified.unlisted.len(),
        });
    }
    let root = lock.root();
    let mut report = MergeReport::default();
    for folder in iter_chat_folders(&pack_dir.join(ARCHIVE_DIR))? {
        let Some(pack_state) = load_state(&folder)? else {
            continue;
        };
        let mut months: BTreeMap<String, Vec<MessageRecord>> = BTreeMap::new();
        for part in list_parts(&folder)? {
            let Some(month) = part
                .file_name()
                .and_then(|name| name.to_str())
                .and_then(parse_part_name)
                .map(|(month, _)| month.to_string())
            else {
                continue;
            };
            for record in iter_part_records(&part)? {
                if let Record::Message(message) = record? {
                    months.entry(month.clone()).or_default().push(message);
                }
            }
        }
        let (Some(newest_month), Some(oldest_id)) = (
            months.keys().next_back().cloned(),
            pack_state.oldest_stored_id(),
        ) else {
            continue;
        };
        let live_folder = match find_chat_folder(root, pack_state.chat_id)? {
            Some(found) => found,
            None => root.join(chat_folder_name(
                &slugify(&pack_state.title),
                pack_state.chat_id,
            )),
        };
        let mut state = load_state(&live_folder)?.unwrap_or_else(|| {
            ChatState::new(
                pack_state.chat_id,
                &pack_state.title,
                pack_state.username.as_deref(),
                now,
            )
        });
        let live_oldest = state
            .chunks
            .keys()
            .filter_map(|key| key.split_once('_').map(|(month, _)| month.to_string()))
            .min();
        let before = state.total_records();
        let writer = ChunkWriter::new(&live_folder, max_chunk_bytes, FixedClock(now));
        for (month, messages) in &months {
            state = writer.merge_month(&state, month, messages)?;
            report.months += 1;
        }
        report.added += state.total_records().saturating_sub(before);
        let adjoins = live_oldest.is_none_or(|oldest| {
            next_month_key(&newest_month).is_some_and(|after| after >= oldest)
        });
        if adjoins && state.floor_id > oldest_id {
            state.floor_id = oldest_id;
            state.updated_at = now;
            save_state(&live_folder, &state)?;
            report.floors_lowered.push(state.chat_id);
        }
    }
    Ok(report)
}

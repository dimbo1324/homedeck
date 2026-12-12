use std::fs;
use std::path::{Path, PathBuf};

use homedeck_chats::reader::{
    EMPTY_CHUNK, chunk_info, count_lines, first_message, iter_part_records, iter_records,
    newest_message_date, read_appended, read_part_lines, scan_part,
};
use homedeck_chats::record::write::json_line_bytes;
use homedeck_chats::{ChunkInfo, DeleteRecord, MessageRecord, Record, UtcSeconds};

fn message(msg_id: i64, day: i64) -> Record {
    Record::Message(MessageRecord {
        chat_id: -1_001_234_567_890,
        msg_id,
        date: UtcSeconds(1_790_000_000 + day * 86_400),
        fetched_at: UtcSeconds(1_800_000_000),
        text: format!("message {msg_id}"),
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
    })
}

fn delete(ids: &[i64]) -> Record {
    Record::Delete(DeleteRecord {
        chat_id: -1_001_234_567_890,
        msg_ids: ids.to_vec(),
        fetched_at: UtcSeconds(1_800_000_000),
        detected_by: "event".to_string(),
    })
}

fn write_part(dir: &Path, name: &str, records: &[Record]) -> PathBuf {
    let bytes: Vec<u8> = records.iter().flat_map(json_line_bytes).collect();
    let path = dir.join(name);
    fs::write(&path, bytes).expect("write part");
    path
}

#[test]
fn read_part_lines_keeps_the_original_bytes_of_every_line() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("2026-11_001.jsonl");
    let known = json_line_bytes(&message(1, 0));
    let unknown = br#"{"v":2,"kind":"reaction","z":1,"a":{"y":1,"b":2}}"#;
    let with_raw = br#"{"v":1,"kind":"message","source":"telegram","chat_id":1,"msg_id":2,"date":"2026-11-30T15:04:05Z","edit_date":null,"fetched_at":"2026-11-30T15:04:09Z","sender_id":null,"sender_name":null,"sender_username":null,"text":"x","reply_to_msg_id":null,"topic_id":null,"grouped_id":null,"forwarded":false,"service":null,"link":null,"media":null,"raw":{"z":1,"a":[2,1]}}"#;
    let mut file = known.clone();
    file.extend_from_slice(unknown);
    file.extend_from_slice(b"\n\n   \n");
    file.extend_from_slice(with_raw);
    file.extend_from_slice(b"\r\n");
    file.extend_from_slice(b"{\"cut\":");
    fs::write(&path, file).expect("write");

    let lines = read_part_lines(&path).expect("read");
    assert_eq!(lines.len(), 4);
    assert_eq!(lines[0].data, known);
    assert!(lines[0].record.is_some());
    assert_eq!(lines[1].data, [unknown.as_slice(), b"\n"].concat());
    assert_eq!(lines[1].record, None);
    assert_eq!(lines[2].data, [with_raw.as_slice(), b"\n"].concat());
    assert!(matches!(lines[2].record, Some(Record::Message(_))));
    assert_eq!(lines[3].data, b"{\"cut\":\n");
    assert_eq!(lines[3].record, None);
}

#[test]
fn iter_part_records_skips_what_does_not_parse_and_counts_it() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = write_part(dir.path(), "p.jsonl", &[message(1, 0), message(2, 0)]);
    let mut bytes = fs::read(&path).expect("read");
    bytes.extend_from_slice(b"not json\n{\"cut\":");
    fs::write(&path, bytes).expect("write");
    let mut records = iter_part_records(&path).expect("open");
    let found: Vec<_> = records
        .by_ref()
        .map(|record| record.expect("readable"))
        .collect();
    assert_eq!(found.len(), 2);
    assert_eq!(records.skipped(), 2);
}

#[test]
fn iter_records_chains_parts_in_the_order_given() {
    let dir = tempfile::tempdir().expect("tempdir");
    let first = write_part(dir.path(), "a.jsonl", &[message(1, 0)]);
    let second = write_part(dir.path(), "b.jsonl", &[message(2, 0), delete(&[1])]);
    let parts = [first, second];
    let ids: Vec<_> = iter_records(&parts)
        .map(|record| record.expect("readable").sort_id())
        .collect();
    assert_eq!(ids, [1, 2, 1]);
}

#[test]
fn iter_records_reports_a_part_that_cannot_be_opened() {
    let dir = tempfile::tempdir().expect("tempdir");
    let present = write_part(dir.path(), "a.jsonl", &[message(1, 0)]);
    let parts = [present, dir.path().join("missing.jsonl")];
    let results: Vec<_> = iter_records(&parts).collect();
    assert_eq!(results.len(), 2);
    assert!(results[0].is_ok());
    assert!(results[1].is_err());
}

#[test]
fn a_part_is_streamed_without_loading_it_whole() {
    let dir = tempfile::tempdir().expect("tempdir");
    let records: Vec<_> = (1..=2000).map(|id| message(id, 0)).collect();
    let path = write_part(dir.path(), "big.jsonl", &records);
    let mut iterator = iter_part_records(&path).expect("open");
    assert!(iterator.next().is_some());
    assert!(iterator.bytes_read() < fs::metadata(&path).expect("meta").len());
    assert_eq!(iterator.count(), 1999);
}

#[test]
fn read_appended_never_hands_out_a_half_written_last_line() {
    let dir = tempfile::tempdir().expect("tempdir");
    let first = json_line_bytes(&message(1, 0));
    let second = json_line_bytes(&message(2, 0));
    let path = dir.path().join("p.jsonl");

    let mut bytes = first.clone();
    bytes.extend_from_slice(&second[..second.len() / 2]);
    fs::write(&path, &bytes).expect("write");
    let (records, offset) = read_appended(&path, 0).expect("read");
    assert_eq!(records.len(), 1);
    assert_eq!(offset, first.len() as u64);

    bytes.truncate(first.len());
    bytes.extend_from_slice(&second);
    fs::write(&path, &bytes).expect("write");
    let (records, offset) = read_appended(&path, offset).expect("read");
    assert_eq!(records.len(), 1);
    assert_eq!(records[0].sort_id(), 2);
    assert_eq!(offset, bytes.len() as u64);

    let (records, again) = read_appended(&path, offset).expect("read");
    assert!(records.is_empty());
    assert_eq!(again, offset);
}

#[test]
fn read_appended_with_no_newline_yet_reads_nothing_and_does_not_move() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("p.jsonl");
    fs::write(&path, b"{\"v\":1").expect("write");
    let (records, offset) = read_appended(&path, 0).expect("read");
    assert!(records.is_empty());
    assert_eq!(offset, 0);
}

#[test]
fn read_appended_skips_blank_and_unparsable_complete_lines() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("p.jsonl");
    let mut bytes = b"\n  \ngarbage\n".to_vec();
    bytes.extend(json_line_bytes(&message(5, 0)));
    fs::write(&path, &bytes).expect("write");
    let (records, offset) = read_appended(&path, 0).expect("read");
    assert_eq!(records.len(), 1);
    assert_eq!(offset, bytes.len() as u64);
}

#[test]
fn chunk_info_counts_every_record_but_takes_ids_from_messages_only() {
    let records = [message(10, 0), delete(&[99]), message(7, 0), message(12, 0)];
    let info = chunk_info(&records, 321, EMPTY_CHUNK);
    assert_eq!(
        info,
        ChunkInfo {
            records: 4,
            first_id: 7,
            last_id: 12,
            bytes: 321
        }
    );
}

#[test]
fn chunk_info_extends_a_base_and_ignores_a_base_without_ids() {
    let base = ChunkInfo {
        records: 3,
        first_id: 10,
        last_id: 20,
        bytes: 1,
    };
    let more = [message(25, 0), message(5, 0)];
    assert_eq!(
        chunk_info(&more, 99, base),
        ChunkInfo {
            records: 5,
            first_id: 5,
            last_id: 25,
            bytes: 99
        }
    );
    let empty_base = ChunkInfo {
        records: 2,
        first_id: 0,
        last_id: 0,
        bytes: 1,
    };
    assert_eq!(
        chunk_info(&[message(8, 0)], 10, empty_base),
        ChunkInfo {
            records: 3,
            first_id: 8,
            last_id: 8,
            bytes: 10
        }
    );
    assert_eq!(
        chunk_info(&[delete(&[1])], 4, EMPTY_CHUNK),
        ChunkInfo {
            records: 1,
            first_id: 0,
            last_id: 0,
            bytes: 4
        }
    );
}

#[test]
fn scan_part_matches_chunk_info_over_the_whole_file() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = write_part(
        dir.path(),
        "p.jsonl",
        &[message(3, 0), message(4, 0), delete(&[4]), message(9, 1)],
    );
    let size = fs::metadata(&path).expect("meta").len();
    assert_eq!(
        scan_part(&path).expect("scan"),
        ChunkInfo {
            records: 4,
            first_id: 3,
            last_id: 9,
            bytes: size
        }
    );
}

#[test]
fn scan_part_of_an_empty_file_is_the_empty_chunk() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("p.jsonl");
    fs::write(&path, b"").expect("write");
    assert_eq!(scan_part(&path).expect("scan"), EMPTY_CHUNK);
    assert_eq!(count_lines(&path).expect("count"), 0);
}

#[test]
fn count_lines_counts_non_empty_lines_parsable_or_not() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("p.jsonl");
    fs::write(&path, b"a\n\n  \nb\nc").expect("write");
    assert_eq!(count_lines(&path).expect("count"), 3);
}

#[test]
fn first_message_skips_parts_without_one_and_can_pass_over_unreadable_parts() {
    let dir = tempfile::tempdir().expect("tempdir");
    let only_delete = write_part(dir.path(), "a.jsonl", &[delete(&[1])]);
    let missing = dir.path().join("b.jsonl");
    let with_message = write_part(
        dir.path(),
        "c.jsonl",
        &[delete(&[2]), message(42, 0), message(43, 0)],
    );
    let parts = [only_delete, missing, with_message];
    assert!(first_message(&parts, false).is_err());
    let found = first_message(&parts, true)
        .expect("skipping")
        .expect("a message");
    assert_eq!(found.msg_id, 42);
    assert_eq!(first_message(&[], false).expect("nothing"), None);
}

#[test]
fn newest_message_date_comes_from_the_last_message_of_the_last_part_that_has_one() {
    let dir = tempfile::tempdir().expect("tempdir");
    let old = write_part(dir.path(), "a.jsonl", &[message(1, 0), message(2, 5)]);
    let newest = write_part(
        dir.path(),
        "b.jsonl",
        &[message(3, 6), message(4, 9), delete(&[4])],
    );
    let only_deletes = write_part(dir.path(), "c.jsonl", &[delete(&[1])]);
    let expected = match message(4, 9) {
        Record::Message(record) => record.date,
        _ => unreachable!(),
    };
    assert_eq!(
        newest_message_date(&[old.clone(), newest.clone()]),
        Some(expected)
    );
    assert_eq!(
        newest_message_date(&[old, newest, only_deletes]),
        Some(expected)
    );
    assert_eq!(newest_message_date(&[]), None);
}

#[test]
fn newest_message_date_reads_a_tail_larger_than_the_first_window() {
    let dir = tempfile::tempdir().expect("tempdir");
    let mut records = vec![message(1, 0)];
    records.extend((0..4000).map(|_| delete(&[1, 2, 3, 4, 5, 6, 7, 8, 9, 10])));
    let path = write_part(dir.path(), "a.jsonl", &records);
    assert!(fs::metadata(&path).expect("meta").len() > 128 * 1024);
    let expected = match message(1, 0) {
        Record::Message(record) => record.date,
        _ => unreachable!(),
    };
    assert_eq!(newest_message_date(&[path]), Some(expected));
}

#[test]
fn newest_message_date_ignores_an_unreadable_part_and_a_cut_last_line() {
    let dir = tempfile::tempdir().expect("tempdir");
    let mut bytes = json_line_bytes(&message(1, 3));
    bytes.extend_from_slice(b"{\"cut\":");
    let path = dir.path().join("a.jsonl");
    fs::write(&path, bytes).expect("write");
    let missing = dir.path().join("zz.jsonl");
    let found = newest_message_date(&[path, missing]).expect("a date");
    assert_eq!(found, UtcSeconds(1_790_000_000 + 3 * 86_400));
}

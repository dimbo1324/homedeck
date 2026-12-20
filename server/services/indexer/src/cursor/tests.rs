use std::path::{Path, PathBuf};

use std::io::Write;

use super::*;

fn file(dir: &tempfile::TempDir, content: &[u8]) -> PathBuf {
    let path = dir.path().join("2026-11_001.jsonl");
    std::fs::write(&path, content).unwrap();
    path
}

fn append(path: &Path, content: &[u8]) {
    let mut file = std::fs::OpenOptions::new().append(true).open(path).unwrap();
    file.write_all(content).unwrap();
}

fn text(lines: &[Vec<u8>]) -> Vec<String> {
    lines
        .iter()
        .map(|l| String::from_utf8(l.clone()).unwrap())
        .collect()
}

#[test]
fn whole_lines_are_read_without_their_newline() {
    let dir = tempfile::tempdir().unwrap();
    let path = file(&dir, b"one\ntwo\nthree\n");
    let mut cursor = PartCursor::start(&path);
    assert_eq!(
        text(&cursor.read_lines(10).unwrap()),
        ["one", "two", "three"]
    );
    assert_eq!(cursor.mark().offset, 14);
    assert!(cursor.read_lines(10).unwrap().is_empty());
}

#[test]
fn a_line_still_being_written_stays_unread_until_it_is_whole() {
    let dir = tempfile::tempdir().unwrap();
    let path = file(&dir, b"one\ntw");
    let mut cursor = PartCursor::start(&path);
    assert_eq!(text(&cursor.read_lines(10).unwrap()), ["one"]);
    assert_eq!(cursor.mark().offset, 4);
    append(&path, b"o\n");
    assert_eq!(text(&cursor.read_lines(10).unwrap()), ["two"]);
}

#[test]
fn a_batch_never_takes_more_lines_than_asked() {
    let dir = tempfile::tempdir().unwrap();
    let path = file(&dir, b"a\nb\nc\nd\ne\n");
    let mut cursor = PartCursor::start(&path);
    assert_eq!(text(&cursor.read_lines(2).unwrap()), ["a", "b"]);
    assert_eq!(cursor.mark().offset, 4);
    assert_eq!(text(&cursor.read_lines(2).unwrap()), ["c", "d"]);
    assert_eq!(text(&cursor.read_lines(2).unwrap()), ["e"]);
}

#[test]
fn a_line_longer_than_a_block_is_read_whole() {
    let dir = tempfile::tempdir().unwrap();
    let long = "x".repeat(BLOCK_BYTES as usize + 100);
    let path = file(&dir, format!("{long}\nshort\n").as_bytes());
    let mut cursor = PartCursor::start(&path);
    let lines = cursor.read_lines(10).unwrap();
    assert_eq!(lines.len(), 2);
    assert_eq!(lines[0].len(), long.len());
}

#[test]
fn a_part_that_only_grew_resumes_where_it_stopped() {
    let dir = tempfile::tempdir().unwrap();
    let path = file(&dir, b"one\ntwo\n");
    let mut cursor = PartCursor::start(&path);
    cursor.read_lines(10).unwrap();
    let mark = cursor.mark();
    append(&path, b"three\n");
    let mut resumed = PartCursor::resume(&path, mark)
        .unwrap()
        .expect("unchanged so far");
    assert_eq!(text(&resumed.read_lines(10).unwrap()), ["three"]);
}

#[test]
fn a_changed_beginning_is_a_rewrite() {
    let dir = tempfile::tempdir().unwrap();
    let path = file(&dir, b"one\ntwo\n");
    let mut cursor = PartCursor::start(&path);
    cursor.read_lines(10).unwrap();
    let mark = cursor.mark();
    std::fs::write(&path, b"ONE\ntwo\nthree\n").unwrap();
    assert!(PartCursor::resume(&path, mark).unwrap().is_none());
}

#[test]
fn a_changed_end_of_what_was_read_is_a_rewrite_even_if_the_beginning_matches() {
    let dir = tempfile::tempdir().unwrap();
    let head = "h".repeat(5000);
    let path = file(&dir, format!("{head}\ntail-a\n").as_bytes());
    let mut cursor = PartCursor::start(&path);
    cursor.read_lines(10).unwrap();
    let mark = cursor.mark();
    std::fs::write(&path, format!("{head}\ntail-b\nmore\n")).unwrap();
    assert!(PartCursor::resume(&path, mark).unwrap().is_none());
}

#[test]
fn a_part_shorter_than_the_mark_is_a_rewrite() {
    let dir = tempfile::tempdir().unwrap();
    let path = file(&dir, b"one\ntwo\nthree\n");
    let mut cursor = PartCursor::start(&path);
    cursor.read_lines(10).unwrap();
    let mark = cursor.mark();
    std::fs::write(&path, b"one\n").unwrap();
    assert!(PartCursor::resume(&path, mark).unwrap().is_none());
}

#[test]
fn the_checksums_of_a_resumed_cursor_equal_those_of_one_that_read_straight_through() {
    let dir = tempfile::tempdir().unwrap();
    let body: String = (0..2000).map(|i| format!("line number {i}\n")).collect();
    let path = file(&dir, body.as_bytes());
    let mut straight = PartCursor::start(&path);
    while !straight.read_lines(100).unwrap().is_empty() {}
    let mut stepped = PartCursor::start(&path);
    stepped.read_lines(700).unwrap();
    let mut resumed = PartCursor::resume(&path, stepped.mark()).unwrap().unwrap();
    while !resumed.read_lines(100).unwrap().is_empty() {}
    assert_eq!(straight.mark(), resumed.mark());
}

#[test]
fn a_missing_part_is_an_io_error() {
    let dir = tempfile::tempdir().unwrap();
    let missing = dir.path().join("2026-11_009.jsonl");
    let mark = Mark {
        offset: 0,
        head_crc: 0,
        tail_crc: 0,
    };
    assert!(PartCursor::resume(&missing, mark).is_err());
    assert!(PartCursor::start(&missing).read_lines(1).is_err());
}

#[test]
fn an_empty_part_has_the_checksum_of_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let path = file(&dir, b"");
    let mut cursor = PartCursor::start(&path);
    assert!(cursor.read_lines(5).unwrap().is_empty());
    assert_eq!(
        cursor.mark(),
        Mark {
            offset: 0,
            head_crc: 0,
            tail_crc: 0
        }
    );
}

use std::io::Write;

use super::*;
use crate::cursor::Mark;

fn part(dir: &tempfile::TempDir, content: &str) -> PartFile {
    let path = dir.path().join("2026-11_001.jsonl");
    std::fs::write(&path, content).unwrap();
    PartFile {
        name: "2026-11_001.jsonl".into(),
        key: "2026-11_001".into(),
        size: content.len() as u64,
        path,
    }
}

fn row(mark: Option<Mark>, records: i64) -> ProgressRow {
    ProgressRow {
        part: "2026-11_001.jsonl".into(),
        bytes_indexed: mark.map_or(0, |m| m.offset as i64),
        records_indexed: records,
        head_crc: mark.map(|m| i64::from(m.head_crc)),
        tail_crc: mark.map(|m| i64::from(m.tail_crc)),
    }
}

fn mark_after(part: &PartFile) -> Mark {
    let mut cursor = PartCursor::start(&part.path);
    while !cursor.read_lines(100).unwrap().is_empty() {}
    cursor.mark()
}

fn is_read(plan: &Plan, rewrite: bool, existed: bool, base: u64) -> bool {
    matches!(plan, Plan::Read { rewrite: r, existed: e, base_records: b, .. } if *r == rewrite && *e == existed && *b == base)
}

#[test]
fn a_part_with_no_progress_is_read_from_its_start() {
    let dir = tempfile::tempdir().unwrap();
    let plan = plan_part(&part(&dir, "a\nb\n"), None, false).unwrap();
    assert!(is_read(&plan, false, false, 0));
}

#[test]
fn a_part_read_to_its_end_is_up_to_date() {
    let dir = tempfile::tempdir().unwrap();
    let file = part(&dir, "a\nb\n");
    let plan = plan_part(&file, Some(&row(Some(mark_after(&file)), 2)), false).unwrap();
    assert!(matches!(plan, Plan::UpToDate));
}

#[test]
fn a_part_that_grew_is_read_from_the_mark_and_keeps_its_count() {
    let dir = tempfile::tempdir().unwrap();
    let file = part(&dir, "a\nb\n");
    let progress = row(Some(mark_after(&file)), 2);
    std::fs::OpenOptions::new().append(true).open(&file.path).unwrap().write_all(b"c\n").unwrap();
    let grown = PartFile { size: 6, ..file };
    let plan = plan_part(&grown, Some(&progress), false).unwrap();
    assert!(is_read(&plan, false, true, 2));
}

#[test]
fn a_rewritten_shrunk_or_reset_part_is_read_again_whole() {
    let dir = tempfile::tempdir().unwrap();
    let file = part(&dir, "alpha\nbeta\n");
    let progress = row(Some(mark_after(&file)), 2);
    let rewritten = part(&dir, "ALPHA\nbeta\nmore\n");
    assert!(is_read(&plan_part(&rewritten, Some(&progress), false).unwrap(), true, true, 0));
    let shrunk = part(&dir, "al\n");
    assert!(is_read(&plan_part(&shrunk, Some(&progress), false).unwrap(), true, true, 0));
    let same = part(&dir, "alpha\nbeta\n");
    assert!(is_read(&plan_part(&same, Some(&row(None, 0)), false).unwrap(), true, true, 0), "a reset row");
    assert!(is_read(&plan_part(&same, Some(&progress), true).unwrap(), true, true, 0), "forced");
}

#[test]
fn only_basic_groups_get_a_kind_from_their_id() {
    assert_eq!(infer_kind(-123).as_deref(), Some("group"));
    assert_eq!(infer_kind(-999_999_999_999).as_deref(), Some("group"));
    assert_eq!(infer_kind(-1_000_000_000_000), None);
    assert_eq!(infer_kind(-1_001_234_567_890), None);
    assert_eq!(infer_kind(5), None);
}

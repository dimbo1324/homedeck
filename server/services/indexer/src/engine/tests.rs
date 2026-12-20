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
    std::fs::OpenOptions::new()
        .append(true)
        .open(&file.path)
        .unwrap()
        .write_all(b"c\n")
        .unwrap();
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
    assert!(is_read(
        &plan_part(&rewritten, Some(&progress), false).unwrap(),
        true,
        true,
        0
    ));
    let shrunk = part(&dir, "al\n");
    assert!(is_read(
        &plan_part(&shrunk, Some(&progress), false).unwrap(),
        true,
        true,
        0
    ));
    let same = part(&dir, "alpha\nbeta\n");
    assert!(
        is_read(
            &plan_part(&same, Some(&row(None, 0)), false).unwrap(),
            true,
            true,
            0
        ),
        "a reset row"
    );
    assert!(
        is_read(
            &plan_part(&same, Some(&progress), true).unwrap(),
            true,
            true,
            0
        ),
        "forced"
    );
}

#[test]
fn only_basic_groups_get_a_kind_from_their_id() {
    assert_eq!(infer_kind(-123).as_deref(), Some("group"));
    assert_eq!(infer_kind(-999_999_999_999).as_deref(), Some("group"));
    assert_eq!(infer_kind(-1_000_000_000_000), None);
    assert_eq!(infer_kind(-1_001_234_567_890), None);
    assert_eq!(infer_kind(5), None);
}

mod logging {
    use std::sync::atomic::AtomicBool;
    use std::sync::{Arc, Mutex};

    use serde_json::Value;
    use server_common::logging::{JsonLayer, Sink};
    use tracing_subscriber::EnvFilter;
    use tracing_subscriber::layer::SubscriberExt;

    use crate::engine::{ChatOutcome, observe_chat};
    use crate::error::IndexError;

    #[derive(Default)]
    struct Buffer(Mutex<Vec<u8>>);

    impl Sink for Buffer {
        fn line(&self, line: &[u8]) {
            self.0.lock().unwrap().extend_from_slice(line);
        }
    }

    fn capture(
        filter: &str,
        state_changed: bool,
        outcome: Result<ChatOutcome, IndexError>,
    ) -> Vec<Value> {
        let buffer = Arc::new(Buffer::default());
        let layer = JsonLayer::new("indexer", buffer.clone(), Arc::new(AtomicBool::new(false)));
        let subscriber = tracing_subscriber::registry()
            .with(EnvFilter::new(filter))
            .with(layer);
        let runtime = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        tracing::subscriber::with_default(subscriber, || {
            let _ = runtime.block_on(observe_chat(-1001234567890, state_changed, async {
                outcome
            }));
        });
        let bytes = buffer.0.lock().unwrap().clone();
        String::from_utf8(bytes)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    }

    const ALLOWED: [&str; 11] = [
        "ts",
        "level",
        "service",
        "target",
        "msg",
        "process",
        "chat_id",
        "outcome",
        "elapsed_ms",
        "events",
        "error",
    ];

    #[test]
    fn a_chat_that_took_rows_ends_ok_with_its_id_and_count_and_nothing_else() {
        let lines = capture(
            "info",
            true,
            Ok(ChatOutcome::Done {
                changed: true,
                events: 42,
                dropped: 0,
            }),
        );
        assert_eq!(lines.len(), 1);
        let line = lines[0].as_object().unwrap();
        assert_eq!(line["process"], "indexer.chat_sync");
        assert_eq!(line["outcome"], "ok");
        assert_eq!(line["chat_id"], -1001234567890_i64);
        assert_eq!(line["events"], 42);
        assert_eq!(line["level"], "info");
        for key in line.keys() {
            assert!(ALLOWED.contains(&key.as_str()), "unexpected field {key}");
        }
    }

    #[test]
    fn a_chat_with_nothing_new_is_skipped_and_postponed_too() {
        let lines = capture(
            "info",
            true,
            Ok(ChatOutcome::Done {
                changed: false,
                events: 0,
                dropped: 0,
            }),
        );
        assert_eq!(lines[0]["outcome"], "skipped");
        assert!(lines[0].get("postponed").is_none());
        let lines = capture("info", true, Ok(ChatOutcome::Postponed));
        assert_eq!(lines[0]["outcome"], "skipped");
        assert_eq!(lines[0]["postponed"], true);
    }

    #[test]
    fn a_chat_whose_rows_left_the_archive_says_how_many_were_dropped() {
        let lines = capture(
            "info",
            true,
            Ok(ChatOutcome::Done {
                changed: true,
                events: 0,
                dropped: 7,
            }),
        );
        assert_eq!(lines[0]["outcome"], "ok");
        assert_eq!(lines[0]["dropped"], 7);
        assert_eq!(lines[0]["events"], 0);
    }

    #[test]
    fn a_chat_whose_state_did_not_change_is_only_a_debug_line() {
        assert!(
            capture(
                "info",
                false,
                Ok(ChatOutcome::Done {
                    changed: false,
                    events: 0,
                    dropped: 0
                })
            )
            .is_empty()
        );
        let lines = capture(
            "debug",
            false,
            Ok(ChatOutcome::Done {
                changed: false,
                events: 0,
                dropped: 0,
            }),
        );
        assert_eq!(lines[0]["level"], "debug");
        assert_eq!(lines[0]["outcome"], "skipped");
    }

    #[test]
    fn a_chat_that_failed_says_so_with_the_reason() {
        let failure = IndexError::Io(std::io::Error::other("part vanished"));
        let lines = capture("info", true, Err(failure));
        assert_eq!(lines[0]["outcome"], "failed");
        assert_eq!(lines[0]["error"], "file system: part vanished");
    }
}

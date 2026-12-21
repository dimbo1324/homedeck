use homedeck_chats::UtcSeconds;
use homedeck_chats::layout::part_file_name;
use homedeck_chats::state::load_state;
use pretty_assertions::assert_eq;
use server_common::storage::{PartDirs, PartEntry, PartMeta, Registry};

use super::*;

fn message(msg_id: i64, date: &str, text: &str) -> String {
    serde_json::json!({
        "v": 1, "kind": "message", "source": "telegram", "chat_id": -1001, "msg_id": msg_id,
        "date": date, "edit_date": null, "fetched_at": date, "sender_id": 7,
        "sender_name": null, "sender_username": null, "text": text, "reply_to_msg_id": null,
        "topic_id": null, "grouped_id": null, "forwarded": false, "service": null,
        "link": null, "media": null,
    })
    .to_string()
}

struct Disks {
    dir: tempfile::TempDir,
}

impl Disks {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        for folder in ["data/archive", "data/config", "parts/2/archive"] {
            std::fs::create_dir_all(dir.path().join(folder)).unwrap();
        }
        PartMeta::new(2, "inst", "2026-12-01T00:00:00Z".parse().unwrap())
            .write(&dir.path().join("parts/2/part.json"))
            .unwrap();
        Self { dir }
    }

    fn storage(&self, attached: bool) -> Storage {
        let mut registry = Registry::single();
        registry.installation = "inst".to_string();
        registry = registry
            .with_part(PartEntry {
                number: 2,
                host_path: "E:/two".to_string(),
                opened_at: "2026-12-01T00:00:00Z".parse().unwrap(),
                attached,
            })
            .unwrap();
        Storage::new(
            registry,
            PartDirs::under(&self.dir.path().join("data")),
            self.dir.path().join("parts"),
            self.dir.path().join("data/config/storage.toml"),
        )
    }

    fn chat(&self, part: u32, last_id: i64, files: &[(&str, Vec<String>)]) -> PathBuf {
        let root = if part == 1 {
            self.dir.path().join("data/archive")
        } else {
            self.dir.path().join(format!("parts/{part}/archive"))
        };
        let folder = root.join("example_-1001");
        std::fs::create_dir_all(&folder).unwrap();
        for (name, lines) in files {
            let body: String = lines.iter().map(|line| format!("{line}\n")).collect();
            std::fs::write(folder.join(name), body).unwrap();
        }
        let mut state = ChatState::new(-1001, "Example", None, UtcSeconds(1_700_000_000));
        state.last_id = last_id;
        state.phase = "live".to_string();
        save_state(&folder, &state).unwrap();
        folder
    }

    fn target(&self) -> PathBuf {
        self.dir.path().join("joined")
    }
}

fn args(to: PathBuf) -> StorageJoinArgs {
    StorageJoinArgs {
        to,
        allow_missing: false,
    }
}

const OCT: &str = "2026-10-05T10:00:00Z";
const DEC: &str = "2026-12-18T10:00:00Z";

fn read(path: &Path) -> Vec<String> {
    std::fs::read_to_string(path)
        .unwrap()
        .lines()
        .map(str::to_string)
        .collect()
}

#[test]
fn every_month_of_every_part_is_in_the_result_and_the_later_message_wins() {
    let disks = Disks::new();
    let first = disks.chat(
        1,
        900,
        &[
            ("2026-10_001.jsonl", vec![message(1, OCT, "october")]),
            ("2026-12_001.jsonl", vec![message(2, DEC, "old version")]),
        ],
    );
    let second = disks.chat(
        2,
        950,
        &[(
            "2026-12_001.jsonl",
            vec![message(2, DEC, "new version"), message(3, DEC, "later")],
        )],
    );
    let before = (
        std::fs::read(first.join("2026-12_001.jsonl")).unwrap(),
        std::fs::read(second.join("2026-12_001.jsonl")).unwrap(),
    );

    let report = run_over(&disks.storage(true), &args(disks.target())).unwrap();
    assert_eq!((report.chats, report.months, report.records), (1, 2, 3));

    let out = disks.target().join("example_-1001");
    assert_eq!(read(&out.join(part_file_name("2026-10", 1))).len(), 1);
    let december = read(&out.join(part_file_name("2026-12", 1)));
    assert_eq!(december.len(), 2);
    assert!(december[0].contains("new version") && december[1].contains("later"));

    assert_eq!(
        std::fs::read(first.join("2026-12_001.jsonl")).unwrap(),
        before.0
    );
    assert_eq!(
        std::fs::read(second.join("2026-12_001.jsonl")).unwrap(),
        before.1
    );
}

#[test]
fn the_state_is_the_newest_parts_with_chunks_rebuilt_from_the_files() {
    let disks = Disks::new();
    disks.chat(
        1,
        900,
        &[("2026-10_001.jsonl", vec![message(1, OCT, "october")])],
    );
    disks.chat(
        2,
        950,
        &[("2026-12_001.jsonl", vec![message(3, DEC, "later")])],
    );
    run_over(&disks.storage(true), &args(disks.target())).unwrap();
    let state = load_state(&disks.target().join("example_-1001"))
        .unwrap()
        .unwrap();
    assert_eq!(state.last_id, 950);
    assert_eq!(
        state.chunks.keys().map(String::as_str).collect::<Vec<_>>(),
        ["2026-10_001", "2026-12_001"]
    );
    assert_eq!(state.chunks["2026-10_001"].records, 1);
}

#[test]
fn other_records_are_kept_once_even_when_both_parts_hold_them() {
    let disks = Disks::new();
    let edit = serde_json::json!({
        "v": 1, "kind": "edit", "chat_id": -1001, "msg_id": 2, "edit_date": DEC,
        "text": "edited", "media": null, "detected_by": "event", "fetched_at": DEC,
    })
    .to_string();
    disks.chat(
        1,
        900,
        &[(
            "2026-12_001.jsonl",
            vec![message(2, DEC, "x"), edit.clone()],
        )],
    );
    disks.chat(
        2,
        900,
        &[("2026-12_001.jsonl", vec![message(2, DEC, "x"), edit])],
    );
    let report = run_over(&disks.storage(true), &args(disks.target())).unwrap();
    assert_eq!(report.records, 2);
}

#[test]
fn a_part_that_is_not_online_refuses_the_join_unless_told_to_go_on() {
    let disks = Disks::new();
    disks.chat(
        1,
        900,
        &[("2026-10_001.jsonl", vec![message(1, OCT, "october")])],
    );
    let away = disks.storage(false);
    assert!(matches!(
        run_over(&away, &args(disks.target())),
        Err(CliError::Usage(_))
    ));
    assert!(!disks.target().exists());
    let mut go_on = args(disks.target());
    go_on.allow_missing = true;
    assert_eq!(run_over(&away, &go_on).unwrap().parts, [1]);
}

#[test]
fn the_target_must_be_new_or_empty_and_outside_every_part() {
    let disks = Disks::new();
    disks.chat(
        1,
        900,
        &[("2026-10_001.jsonl", vec![message(1, OCT, "october")])],
    );
    std::fs::create_dir_all(disks.target()).unwrap();
    std::fs::write(disks.target().join("keep.txt"), "x").unwrap();
    let storage = disks.storage(true);
    assert!(matches!(
        run_over(&storage, &args(disks.target())),
        Err(CliError::Usage(_))
    ));
    let inside = disks.dir.path().join("data/archive/joined");
    assert!(matches!(
        run_over(&storage, &args(inside)),
        Err(CliError::Usage(_))
    ));
    let around = disks.dir.path().join("data");
    assert!(matches!(
        run_over(&storage, &args(around)),
        Err(CliError::Usage(_))
    ));
}

#[test]
fn media_of_the_parts_is_copied_and_the_later_file_wins() {
    let disks = Disks::new();
    let first = disks.chat(1, 900, &[("2026-12_001.jsonl", vec![message(2, DEC, "x")])]);
    let second = disks.chat(2, 900, &[("2026-12_001.jsonl", vec![message(2, DEC, "x")])]);
    for (folder, content) in [(&first, "old"), (&second, "new")] {
        let media = folder.join("media/2026-12");
        std::fs::create_dir_all(&media).unwrap();
        std::fs::write(media.join("2.ogg"), content).unwrap();
    }
    let report = run_over(&disks.storage(true), &args(disks.target())).unwrap();
    assert_eq!(report.media_files, 1);
    let copied = disks.target().join("example_-1001/media/2026-12/2.ogg");
    assert_eq!(std::fs::read_to_string(copied).unwrap(), "new");
}

#[test]
fn a_month_that_outgrows_a_chunk_is_split_into_numbered_files() {
    let key = key_of(br#"{"kind":"message","msg_id":5}"#);
    assert_eq!(key, Key::Message(5));
    assert_eq!(key_of(b"not json"), Key::Line(b"not json".to_vec()));
}

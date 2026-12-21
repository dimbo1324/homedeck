use homedeck_chats::UtcSeconds;
use homedeck_chats::state::ChunkInfo;
use jiff::Timestamp;
use pretty_assertions::assert_eq;
use server_common::storage::{PartEntry, PartMeta, Registry};

use super::*;

const INSTALLATION: &str = "inst-01";

fn at() -> Timestamp {
    "2026-12-01T00:00:00Z".parse().unwrap()
}

struct Disks {
    dir: tempfile::TempDir,
}

impl Disks {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        for folder in ["data/archive", "data/config", "parts"] {
            std::fs::create_dir_all(dir.path().join(folder)).unwrap();
        }
        Self { dir }
    }

    fn site(&self) -> Site {
        let data = self.dir.path().join("data");
        Site {
            paths: DataPaths {
                archive: data.join("archive"),
                config: data.join("config"),
                exports: data.join("exports"),
                backups: data.join("backups"),
                models: data.join("models"),
                session: data.join("session"),
            },
            parts_root: self.dir.path().join("parts"),
        }
    }

    fn registry(&self, parts: &[(u32, bool)], active: u32) {
        let mut registry = Registry::single();
        registry.installation = INSTALLATION.to_string();
        registry.parts[0].host_path = "C:/data".to_string();
        for (number, attached) in parts {
            registry = registry
                .with_part(PartEntry {
                    number: *number,
                    host_path: format!("E:/part-{number}"),
                    opened_at: at(),
                    attached: *attached,
                })
                .unwrap();
        }
        registry
            .with_active(Kind::Archive, active)
            .unwrap()
            .write(&self.site().paths.config.join("storage.toml"))
            .unwrap();
    }

    fn open(&self, number: u32, installation: &str, state: ArchiveState) {
        let root = self.dir.path().join("parts").join(number.to_string());
        std::fs::create_dir_all(root.join("archive")).unwrap();
        let mut meta = PartMeta::new(number, installation, at());
        meta.archive = state;
        meta.write(&root.join("part.json")).unwrap();
    }

    fn layout(&self) -> Layout {
        parts_layout(&self.site())
    }
}

fn parts_layout(site: &Site) -> Layout {
    layout(&site.storage().unwrap())
}

fn numbers(parts: &[PartRef]) -> Vec<u32> {
    parts.iter().map(|part| part.number).collect()
}

#[test]
fn without_a_registry_there_is_one_part_and_it_is_the_active_one() {
    let disks = Disks::new();
    let found = disks.layout();
    assert_eq!(found.active.as_ref().map(|part| part.number), Some(1));
    assert_eq!(
        found.active.map(|part| part.root),
        Some(disks.site().paths.archive)
    );
    assert!(found.sealed.is_empty() && found.offline.is_empty() && found.skipped.is_empty());
}

#[test]
fn sealed_parts_come_oldest_first_and_the_active_part_is_apart() {
    let disks = Disks::new();
    disks.open(2, INSTALLATION, ArchiveState::Live);
    disks.open(3, INSTALLATION, ArchiveState::Live);
    disks.registry(&[(2, true), (3, true)], 3);
    let found = disks.layout();
    assert_eq!(numbers(&found.sealed), [1, 2]);
    assert_eq!(found.active.map(|part| part.number), Some(3));
}

#[test]
fn a_part_that_is_not_attached_is_offline_and_not_read() {
    let disks = Disks::new();
    disks.open(2, INSTALLATION, ArchiveState::Live);
    disks.registry(&[(2, false)], 1);
    let found = disks.layout();
    assert_eq!(found.offline, [2]);
    assert!(found.sealed.is_empty());
}

#[test]
fn an_attached_part_without_its_file_is_offline() {
    let disks = Disks::new();
    disks.registry(&[(2, true)], 1);
    assert_eq!(disks.layout().offline, [2]);
}

#[test]
fn an_active_part_that_is_offline_is_none_and_never_replaced_by_part_one() {
    let disks = Disks::new();
    disks.open(2, INSTALLATION, ArchiveState::Live);
    disks.registry(&[(2, true)], 2);
    std::fs::remove_file(disks.site().parts_root.join("2/part.json")).unwrap();
    let found = disks.layout();
    assert_eq!(found.active, None);
    assert_eq!(found.active_number, 2);
    assert_eq!(numbers(&found.sealed), [1]);
}

#[test]
fn parts_that_hold_only_copies_are_not_read() {
    let disks = Disks::new();
    disks.open(2, INSTALLATION, ArchiveState::Live);
    for (number, state) in [
        (3, ArchiveState::Empty),
        (4, ArchiveState::Copying),
        (5, ArchiveState::Copied),
    ] {
        disks.open(number, INSTALLATION, state);
    }
    disks.registry(&[(2, true), (3, true), (4, true), (5, true)], 2);
    let found = disks.layout();
    assert_eq!(numbers(&found.sealed), [1]);
    assert_eq!(found.skipped, [3, 4, 5]);
}

#[test]
fn a_disk_of_another_installation_is_not_read_even_as_the_active_part() {
    let disks = Disks::new();
    disks.open(2, "someone-else", ArchiveState::Live);
    disks.open(3, "someone-else", ArchiveState::Live);
    disks.registry(&[(2, true), (3, true)], 2);
    let found = disks.layout();
    assert_eq!(found.active, None);
    assert_eq!(found.skipped, [2, 3]);
    assert_eq!(numbers(&found.sealed), [1]);
}

#[test]
fn a_part_file_that_cannot_be_read_leaves_its_part_out() {
    let disks = Disks::new();
    disks.open(2, INSTALLATION, ArchiveState::Live);
    disks.registry(&[(2, true)], 2);
    std::fs::write(disks.site().parts_root.join("2/part.json"), "{ nope").unwrap();
    let found = disks.layout();
    assert_eq!(found.active, None);
    assert_eq!(found.skipped, [2]);
}

#[test]
fn a_registry_that_cannot_be_read_is_an_error() {
    let disks = Disks::new();
    std::fs::write(
        disks.site().paths.config.join("storage.toml"),
        "installation = [",
    )
    .unwrap();
    assert!(disks.site().storage().is_err());
}

fn row(part: &str, bytes: i64) -> ProgressRow {
    ProgressRow {
        part: part.to_string(),
        bytes_indexed: bytes,
        records_indexed: 1,
        head_crc: Some(1),
        tail_crc: Some(2),
    }
}

#[test]
fn the_rows_of_each_part_are_told_apart_and_lose_their_prefix() {
    let rows = vec![
        row("2026-11_001.jsonl", 10),
        row("p2:2026-11_001.jsonl", 20),
        row("p3:2026-12_001.jsonl", 30),
        row("p02:broken.jsonl", 40),
        row("", 50),
    ];
    let first: Vec<(String, i64)> = own_rows(rows.clone(), 1)
        .into_iter()
        .map(|row| (row.part, row.bytes_indexed))
        .collect();
    assert_eq!(first, [("2026-11_001.jsonl".to_string(), 10)]);
    let second: Vec<(String, i64)> = own_rows(rows.clone(), 2)
        .into_iter()
        .map(|row| (row.part, row.bytes_indexed))
        .collect();
    assert_eq!(second, [("2026-11_001.jsonl".to_string(), 20)]);
    assert!(own_rows(rows, 4).is_empty());
}

fn state_with(chunks: &[(&str, u64)]) -> ChatState {
    let mut state = ChatState::new(-1001, "Example", None, UtcSeconds(1_700_000_000));
    for (key, bytes) in chunks {
        state.chunks.insert(
            (*key).to_string(),
            ChunkInfo {
                records: 1,
                first_id: 1,
                last_id: 1,
                bytes: *bytes,
            },
        );
    }
    state
}

#[test]
fn a_sealed_chat_is_pending_until_every_listed_file_is_read_to_its_size() {
    let state = state_with(&[("2026-10_001", 100), ("2026-11_001", 200)]);
    assert!(sealed_pending(&state, &[]), "nothing read yet");
    assert!(
        sealed_pending(&state, &[row("2026-10_001.jsonl", 100)]),
        "one file missing"
    );
    assert!(sealed_pending(
        &state,
        &[row("2026-10_001.jsonl", 100), row("2026-11_001.jsonl", 150)]
    ));
    assert!(!sealed_pending(
        &state,
        &[row("2026-10_001.jsonl", 100), row("2026-11_001.jsonl", 200)]
    ));
}

#[test]
fn a_reset_row_makes_a_sealed_chat_pending_again() {
    let state = state_with(&[("2026-10_001", 100)]);
    let mut reset = row("2026-10_001.jsonl", 100);
    reset.head_crc = None;
    reset.tail_crc = None;
    assert!(sealed_pending(&state, &[reset]));
}

#[test]
fn a_sealed_chat_that_lists_nothing_is_never_pending() {
    assert!(!sealed_pending(&state_with(&[]), &[]));
}

#[test]
fn a_row_that_grew_past_the_state_is_pending_too() {
    let state = state_with(&[("2026-10_001", 100)]);
    assert!(sealed_pending(&state, &[row("2026-10_001.jsonl", 101)]));
}

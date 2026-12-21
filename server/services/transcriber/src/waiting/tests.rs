use server_common::events::MediaType;
use server_common::storage::{PartDirs, PartEntry, PartMeta, Registry};

use super::*;

fn job(file_path: &str) -> MediaJob {
    MediaJob {
        chat_id: -1001,
        msg_id: 1,
        date: "2026-12-01T10:00:00Z".parse().unwrap(),
        media_type: MediaType::Voice,
        file_path: file_path.to_string(),
        sha256: "0".repeat(64),
        mime: None,
        size: None,
        duration_s: None,
        grouped_id: None,
        lang_hint: None,
        candidate: false,
    }
}

struct Disks {
    dir: tempfile::TempDir,
}

impl Disks {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("data/archive")).unwrap();
        std::fs::create_dir_all(dir.path().join("parts/2")).unwrap();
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
}

#[test]
fn a_recording_of_an_online_part_is_ready_and_one_of_a_part_that_is_away_is_not() {
    let disks = Disks::new();
    assert!(part_is_back(
        &disks.storage(true),
        &job("p2/chat/media/1.ogg")
    ));
    assert!(!part_is_back(
        &disks.storage(false),
        &job("p2/chat/media/1.ogg")
    ));
    std::fs::remove_file(disks.dir.path().join("parts/2/part.json")).unwrap();
    assert!(!part_is_back(
        &disks.storage(true),
        &job("p2/chat/media/1.ogg")
    ));
}

#[test]
fn a_recording_of_part_one_is_ready_while_its_archive_is_there() {
    let disks = Disks::new();
    assert!(part_is_back(&disks.storage(true), &job("chat/media/1.ogg")));
    std::fs::remove_dir_all(disks.dir.path().join("data/archive")).unwrap();
    assert!(!part_is_back(
        &disks.storage(true),
        &job("chat/media/1.ogg")
    ));
}

#[test]
fn a_path_that_names_no_known_part_is_ready_so_that_it_is_failed_and_not_kept_for_ever() {
    let disks = Disks::new();
    let storage = disks.storage(false);
    assert!(part_is_back(&storage, &job("p7/chat/media/1.ogg")));
    assert!(part_is_back(&storage, &job("p2")));
    assert!(part_is_back(&storage, &job("p1/chat/media/1.ogg")));
}

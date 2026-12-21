use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use homedeck_chats::UtcSeconds;
use homedeck_chats::reader::scan_part;
use homedeck_chats::state::{ChatState, load_state, save_state};
use pretty_assertions::assert_eq;
use server_common::env::DataPaths;
use server_common::storage::{PartEntry, PartMeta, Registry};

use super::*;

const INSTALLATION: &str = "inst-01";
const NOW: &str = "2026-12-21T12:00:00Z";
const OCTOBER: &str = "2026-10_001";
const DECEMBER: &str = "2026-12_001";
const DECEMBER_TWO: &str = "2026-12_002";

fn at(text: &str) -> Timestamp {
    text.parse().unwrap()
}

fn message(chat: i64, msg_id: i64, date: &str, text: &str) -> String {
    serde_json::json!({
        "v": 1, "kind": "message", "source": "telegram", "chat_id": chat, "msg_id": msg_id,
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
        for folder in [
            "data/archive",
            "data/config",
            "data/backups",
            "data/exports",
            "data/models",
            "data/session",
        ] {
            fs::create_dir_all(dir.path().join(folder)).unwrap();
        }
        let disks = Self { dir };
        disks.open_part(2, INSTALLATION);
        disks.write_registry(2, 1);
        disks
    }

    fn paths(&self) -> DataPaths {
        let data = self.dir.path().join("data");
        DataPaths {
            archive: data.join("archive"),
            config: data.join("config"),
            exports: data.join("exports"),
            backups: data.join("backups"),
            models: data.join("models"),
            session: data.join("session"),
        }
    }

    fn site(&self) -> Site {
        Site {
            paths: self.paths(),
            parts_root: self.parts_root(),
        }
    }

    fn parts_root(&self) -> std::path::PathBuf {
        self.dir.path().join("parts")
    }

    fn storage(&self) -> Storage {
        Storage::load_with(&self.paths(), self.parts_root()).unwrap()
    }

    fn open_part(&self, number: u32, installation: &str) {
        let root = self.parts_root().join(number.to_string());
        fs::create_dir_all(root.join("archive")).unwrap();
        PartMeta::new(number, installation, at("2026-12-01T00:00:00Z"))
            .write(&root.join("part.json"))
            .unwrap();
    }

    fn write_registry(&self, parts: u32, active: u32) {
        let mut registry = Registry::single();
        registry.installation = INSTALLATION.to_string();
        registry.parts[0].host_path = "C:/homedeck/data".to_string();
        for number in 2..=parts {
            registry = registry
                .with_part(PartEntry {
                    number,
                    host_path: format!("E:/homedeck-part-{number}"),
                    opened_at: at("2026-12-01T00:00:00Z"),
                    attached: true,
                })
                .unwrap();
        }
        registry = registry.with_active(Kind::Archive, active).unwrap();
        registry
            .write(&self.paths().config.join("storage.toml"))
            .unwrap();
    }

    fn part_archive(&self, number: u32) -> std::path::PathBuf {
        if number == 1 {
            self.paths().archive
        } else {
            self.parts_root().join(number.to_string()).join("archive")
        }
    }

    fn meta(&self, number: u32) -> PartMeta {
        self.storage().read_meta(number).unwrap()
    }

    fn set_meta_state(&self, number: u32, state: ArchiveState) {
        let mut meta = self.meta(number);
        meta.archive = state;
        self.storage().write_meta(&meta).unwrap();
    }

    fn chat(&self, folder: &str, chat: i64, parts: &[(&str, Vec<String>)]) {
        let root = self.part_archive(1).join(folder);
        fs::create_dir_all(&root).unwrap();
        let mut state = ChatState::new(chat, "Example", None, UtcSeconds(1_700_000_000));
        state.phase = "live".to_string();
        state.last_id = 900;
        state.floor_id = 3;
        state.floor_reason = Some("trim".to_string());
        state.backfill.oldest_done_id = 40;
        for (key, lines) in parts {
            let body: String = lines.iter().map(|line| format!("{line}\n")).collect();
            let path = root.join(format!("{key}.jsonl"));
            fs::write(&path, body).unwrap();
            state
                .chunks
                .insert((*key).to_string(), scan_part(&path).unwrap());
        }
        save_state(&root, &state).unwrap();
    }

    fn standard_chats(&self) {
        self.chat(
            "example_-1001",
            -1001,
            &[
                (
                    OCTOBER,
                    vec![message(-1001, 10, "2026-10-05T10:00:00Z", "old")],
                ),
                (
                    DECEMBER,
                    vec![
                        message(-1001, 800, "2026-12-18T10:00:00Z", "recent"),
                        message(-1001, 801, "2026-12-19T10:00:00Z", "recent too"),
                    ],
                ),
                (
                    DECEMBER_TWO,
                    vec![message(-1001, 900, "2026-12-20T10:00:00Z", "newest")],
                ),
            ],
        );
        self.chat(
            "quiet_-1002",
            -1002,
            &[(
                OCTOBER,
                vec![message(-1002, 5, "2026-10-01T10:00:00Z", "only old")],
            )],
        );
    }
}

fn tree(root: &Path) -> Snapshot {
    fn walk(root: &Path, folder: &Path, found: &mut Snapshot) {
        let Ok(entries) = fs::read_dir(folder) else {
            return;
        };
        for entry in entries {
            let entry = entry.unwrap();
            let path = entry.path();
            if entry.file_type().unwrap().is_dir() {
                walk(root, &path, found);
            } else if entry.file_name() != "_homedeck.lock" {
                let name = path
                    .strip_prefix(root)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/");
                found.insert(name, fs::read(&path).unwrap());
            }
        }
    }
    let mut found = BTreeMap::new();
    walk(root, root, &mut found);
    found
}

type Snapshot = BTreeMap<String, Vec<u8>>;

fn everything(disks: &Disks) -> (Snapshot, Snapshot, Vec<u8>) {
    (
        tree(&disks.part_archive(1)),
        tree(&disks.part_archive(2)),
        fs::read(disks.paths().config.join("storage.toml")).unwrap(),
    )
}

fn switch(disks: &Disks, days: u32) -> Result<Switched, SwitchError> {
    run(&disks.storage(), 2, days, at(NOW))
}

#[test]
fn the_recent_months_are_copied_byte_for_byte() {
    let disks = Disks::new();
    disks.standard_chats();
    let done = switch(&disks, 7).unwrap();
    assert_eq!(
        done,
        Switched {
            number: 2,
            chats: 2,
            files: 2,
            bytes: done.bytes,
            skipped_folders: 0
        }
    );
    let source = disks.part_archive(1).join("example_-1001");
    let copy = disks.part_archive(2).join("example_-1001");
    for key in [DECEMBER, DECEMBER_TWO] {
        let name = format!("{key}.jsonl");
        assert_eq!(
            fs::read(source.join(&name)).unwrap(),
            fs::read(copy.join(&name)).unwrap()
        );
    }
    assert!(!copy.join(format!("{OCTOBER}.jsonl")).exists());
    assert_eq!(
        done.bytes,
        fs::metadata(copy.join(format!("{DECEMBER}.jsonl")))
            .unwrap()
            .len()
            + fs::metadata(copy.join(format!("{DECEMBER_TWO}.jsonl")))
                .unwrap()
                .len()
    );
}

#[test]
fn the_state_is_carried_over_and_only_its_chunks_change() {
    let disks = Disks::new();
    disks.standard_chats();
    switch(&disks, 7).unwrap();
    let before = load_state(&disks.part_archive(1).join("example_-1001"))
        .unwrap()
        .unwrap();
    let after = load_state(&disks.part_archive(2).join("example_-1001"))
        .unwrap()
        .unwrap();
    assert_eq!(
        after.chunks.keys().map(String::as_str).collect::<Vec<_>>(),
        [DECEMBER, DECEMBER_TWO]
    );
    assert_eq!(after.chunks[DECEMBER], before.chunks[DECEMBER]);
    assert_eq!(
        ChatState {
            chunks: BTreeMap::new(),
            ..after.clone()
        },
        ChatState {
            chunks: BTreeMap::new(),
            ..before.clone()
        }
    );
    assert_eq!(
        (after.last_id, after.floor_id, after.backfill.oldest_done_id),
        (900, 3, 40)
    );
    assert_eq!(after.floor_reason.as_deref(), Some("trim"));
    assert_eq!(after.updated_at, before.updated_at);
}

#[test]
fn a_chat_with_nothing_recent_still_continues_from_its_state() {
    let disks = Disks::new();
    disks.standard_chats();
    switch(&disks, 7).unwrap();
    let folder = disks.part_archive(2).join("quiet_-1002");
    let state = load_state(&folder).unwrap().unwrap();
    assert!(state.chunks.is_empty());
    assert_eq!(state.last_id, 900);
    assert!(!folder.join(format!("{OCTOBER}.jsonl")).exists());
}

#[test]
fn a_longer_window_copies_more_months() {
    let disks = Disks::new();
    disks.standard_chats();
    let done = switch(&disks, 70).unwrap();
    assert_eq!(done.files, 4);
    assert!(
        disks
            .part_archive(2)
            .join("quiet_-1002")
            .join(format!("{OCTOBER}.jsonl"))
            .is_file()
    );
}

#[test]
fn the_registry_names_the_new_part_and_the_part_files_tell_the_story() {
    let disks = Disks::new();
    disks.standard_chats();
    switch(&disks, 7).unwrap();
    let storage = disks.storage();
    assert_eq!(storage.active(Kind::Archive), 2);
    assert_eq!(storage.active(Kind::Backups), 1);

    let new = disks.meta(2);
    assert_eq!(new.archive, ArchiveState::Live);
    assert_eq!(new.sealed_at, None);
    assert_eq!(new.chats[&-1001].first_id, 800);
    assert_eq!(new.chats[&-1001].last_id, 900);
    assert_eq!(
        new.chats[&-1001].first_date,
        Some(at("2026-12-18T10:00:00Z"))
    );
    assert_eq!(
        new.chats[&-1001].last_date,
        Some(at("2026-12-20T10:00:00Z"))
    );
    assert!(!new.chats.contains_key(&-1002));

    let old = disks.meta(1);
    assert_eq!(old.archive, ArchiveState::Live);
    assert_eq!(old.sealed_at, Some(at(NOW)));
    assert_eq!(old.chats[&-1001].first_id, 10);
    assert_eq!(old.chats[&-1002].first_id, 5);
    assert!(disks.paths().config.join("part-1.json").is_file());
}

#[test]
fn nothing_in_the_old_archive_is_touched() {
    let disks = Disks::new();
    disks.standard_chats();
    let before = tree(&disks.part_archive(1));
    switch(&disks, 7).unwrap();
    assert_eq!(tree(&disks.part_archive(1)), before);
}

#[test]
fn service_files_media_and_temporaries_stay_behind() {
    let disks = Disks::new();
    disks.standard_chats();
    let root = disks.part_archive(1);
    fs::write(root.join("_trim_log.jsonl"), "{}\n").unwrap();
    let media = root.join("example_-1001/media/2026-12");
    fs::create_dir_all(&media).unwrap();
    fs::write(media.join("801.ogg"), b"voice").unwrap();
    switch(&disks, 7).unwrap();
    let copied = tree(&disks.part_archive(2));
    assert!(
        copied
            .keys()
            .all(|name| !name.contains("media") && !name.starts_with('_'))
    );
    assert!(copied.keys().all(|name| !name.ends_with(".tmp")));
}

#[test]
fn a_crash_at_any_point_may_be_followed_by_a_second_switch() {
    let clean = Disks::new();
    clean.standard_chats();
    switch(&clean, 7).unwrap();
    let expected = (tree(&clean.part_archive(2)), tree(&clean.part_archive(1)));

    for point in [
        Point::Opened,
        Point::ChatCopied(0),
        Point::ChatCopied(1),
        Point::Copied,
        Point::Sealed,
    ] {
        let disks = Disks::new();
        disks.standard_chats();
        let crashed = run_with(&disks.storage(), 2, 7, at(NOW), &mut |reached| {
            if reached == point {
                Err(SwitchError::Io("crash".to_string()))
            } else {
                Ok(())
            }
        });
        assert!(crashed.is_err(), "{point:?}");
        assert_eq!(disks.storage().active(Kind::Archive), 1, "{point:?}");
        assert_ne!(disks.meta(2).archive, ArchiveState::Live, "{point:?}");

        switch(&disks, 7).unwrap();
        assert_eq!(
            (tree(&disks.part_archive(2)), tree(&disks.part_archive(1))),
            expected,
            "{point:?}"
        );
        assert_eq!(disks.storage().active(Kind::Archive), 2, "{point:?}");
        assert_eq!(disks.meta(2).archive, ArchiveState::Live, "{point:?}");
    }
}

#[test]
fn a_crash_after_the_registry_is_a_finished_switch_that_the_next_start_completes() {
    let disks = Disks::new();
    disks.standard_chats();
    let crashed = run_with(&disks.storage(), 2, 7, at(NOW), &mut |reached| {
        if reached == Point::Registered {
            Err(SwitchError::Io("crash".to_string()))
        } else {
            Ok(())
        }
    });
    assert!(crashed.is_err());
    let storage = disks.storage();
    assert_eq!(storage.active(Kind::Archive), 2);
    assert_eq!(disks.meta(2).archive, ArchiveState::Copied);
    assert!(matches!(
        run(&storage, 2, 7, at(NOW)),
        Err(SwitchError::AlreadyActive(2))
    ));

    ensure_active_meta(&storage).unwrap();
    assert_eq!(disks.meta(2).archive, ArchiveState::Live);
}

#[test]
fn a_part_that_wrote_messages_of_its_own_is_never_rewritten() {
    let disks = Disks::new();
    disks.standard_chats();
    switch(&disks, 7).unwrap();
    disks.write_registry(3, 2);
    disks.open_part(3, INSTALLATION);
    let target_before = tree(&disks.part_archive(2));
    let registry_before = fs::read(disks.paths().config.join("storage.toml")).unwrap();

    let refused = run(&disks.storage(), 1, 7, at(NOW));
    assert!(matches!(refused, Err(SwitchError::PartInUse(1))));
    assert_eq!(tree(&disks.part_archive(2)), target_before);
    assert_eq!(
        fs::read(disks.paths().config.join("storage.toml")).unwrap(),
        registry_before
    );
}

#[test]
fn a_live_target_is_refused_without_a_single_write() {
    let disks = Disks::new();
    disks.standard_chats();
    disks.set_meta_state(2, ArchiveState::Live);
    let before = everything(&disks);
    assert!(matches!(switch(&disks, 7), Err(SwitchError::PartInUse(2))));
    assert_eq!(everything(&disks), before);
}

#[test]
fn an_empty_part_that_already_holds_chat_folders_is_not_taken_for_a_copy() {
    let disks = Disks::new();
    disks.standard_chats();
    let stranger = disks.part_archive(2).join("stranger_-7");
    fs::create_dir_all(&stranger).unwrap();
    fs::write(stranger.join("state.json"), "{}").unwrap();
    assert!(matches!(switch(&disks, 7), Err(SwitchError::PartInUse(2))));
    assert!(stranger.join("state.json").is_file());
}

#[test]
fn a_leftover_of_an_earlier_longer_window_is_cleared() {
    let disks = Disks::new();
    disks.standard_chats();
    let crashed = run_with(&disks.storage(), 2, 70, at(NOW), &mut |reached| {
        if reached == Point::Copied {
            Err(SwitchError::Io("crash".to_string()))
        } else {
            Ok(())
        }
    });
    assert!(crashed.is_err());
    assert!(
        disks
            .part_archive(2)
            .join("quiet_-1002")
            .join(format!("{OCTOBER}.jsonl"))
            .is_file()
    );
    switch(&disks, 7).unwrap();
    assert!(
        !disks
            .part_archive(2)
            .join("quiet_-1002")
            .join(format!("{OCTOBER}.jsonl"))
            .exists()
    );
}

#[test]
fn a_target_that_cannot_take_the_archive_changes_nothing() {
    let disks = Disks::new();
    disks.standard_chats();
    let before = everything(&disks);

    assert!(matches!(
        run(&disks.storage(), 1, 7, at(NOW)),
        Err(SwitchError::AlreadyActive(1))
    ));
    assert!(matches!(
        run(&disks.storage(), 7, 7, at(NOW)),
        Err(SwitchError::UnknownPart(7))
    ));

    fs::remove_file(disks.parts_root().join("2/part.json")).unwrap();
    assert!(matches!(
        switch(&disks, 7),
        Err(SwitchError::PartOffline(2))
    ));

    disks.open_part(2, "another-installation");
    assert!(matches!(
        switch(&disks, 7),
        Err(SwitchError::ForeignPart(2))
    ));

    PartMeta::new(5, INSTALLATION, at("2026-12-01T00:00:00Z"))
        .write(&disks.parts_root().join("2/part.json"))
        .unwrap();
    assert!(matches!(
        switch(&disks, 7),
        Err(SwitchError::ForeignPart(2))
    ));

    assert_eq!(tree(&disks.part_archive(1)), before.0);
    assert!(tree(&disks.part_archive(2)).is_empty());
    assert_eq!(
        fs::read(disks.paths().config.join("storage.toml")).unwrap(),
        before.2
    );
}

#[test]
fn a_detached_target_is_offline() {
    let disks = Disks::new();
    disks.standard_chats();
    let mut registry = Registry::read(&disks.paths().config.join("storage.toml"))
        .unwrap()
        .unwrap();
    registry = registry.with_attached(2, false, None).unwrap();
    registry
        .write(&disks.paths().config.join("storage.toml"))
        .unwrap();
    assert!(matches!(
        switch(&disks, 7),
        Err(SwitchError::PartOffline(2))
    ));
}

#[test]
fn an_active_part_that_is_not_attached_cannot_be_copied_from() {
    let disks = Disks::new();
    disks.standard_chats();
    switch(&disks, 7).unwrap();
    disks.write_registry(3, 2);
    disks.open_part(3, INSTALLATION);
    fs::remove_file(disks.parts_root().join("2/part.json")).unwrap();
    assert!(matches!(
        run(&disks.storage(), 3, 7, at(NOW)),
        Err(SwitchError::SourceOffline(2))
    ));
    assert!(tree(&disks.part_archive(3)).is_empty());
}

#[test]
fn a_registry_that_cannot_be_read_is_an_error_and_never_one_part() {
    let disks = Disks::new();
    disks.standard_chats();
    fs::write(
        disks.paths().config.join("storage.toml"),
        "installation = [",
    )
    .unwrap();
    let before = tree(&disks.part_archive(1));
    let refused = run_from_disk(&disks.site(), 2);
    assert!(matches!(refused, Err(SwitchError::Registry(_))));
    assert_eq!(refused.unwrap_err().code(), "registry_unreadable");
    assert_eq!(tree(&disks.part_archive(1)), before);
    assert!(tree(&disks.part_archive(2)).is_empty());
}

#[test]
fn folders_without_a_usable_state_are_skipped_and_counted() {
    let disks = Disks::new();
    disks.standard_chats();
    let broken = disks.part_archive(1).join("broken_-3");
    fs::create_dir_all(&broken).unwrap();
    fs::write(broken.join("state.json"), "{ nope").unwrap();
    fs::create_dir_all(disks.part_archive(1).join("empty_-4")).unwrap();
    let done = switch(&disks, 7).unwrap();
    assert_eq!((done.chats, done.skipped_folders), (2, 2));
    assert!(!disks.part_archive(2).join("broken_-3").exists());
}

#[test]
fn two_folders_claiming_one_chat_are_copied_once() {
    let disks = Disks::new();
    disks.chat(
        "a_-1001",
        -1001,
        &[(
            DECEMBER,
            vec![message(-1001, 800, "2026-12-18T10:00:00Z", "x")],
        )],
    );
    disks.chat(
        "b_-1001",
        -1001,
        &[(
            DECEMBER,
            vec![message(-1001, 800, "2026-12-18T10:00:00Z", "x")],
        )],
    );
    let done = switch(&disks, 7).unwrap();
    assert_eq!((done.chats, done.skipped_folders), (1, 1));
}

#[test]
fn an_archive_in_use_by_another_writer_is_refused() {
    let disks = Disks::new();
    disks.standard_chats();
    let _held = ArchiveLock::acquire(&disks.part_archive(1)).unwrap();
    assert!(matches!(switch(&disks, 7), Err(SwitchError::ArchiveBusy)));
    assert!(tree(&disks.part_archive(2)).is_empty());
}

#[test]
fn the_active_part_is_made_live_and_an_unfinished_seal_is_withdrawn() {
    let disks = Disks::new();
    disks.standard_chats();
    let crashed = run_with(&disks.storage(), 2, 7, at(NOW), &mut |reached| {
        if reached == Point::Sealed {
            Err(SwitchError::Io("crash".to_string()))
        } else {
            Ok(())
        }
    });
    assert!(crashed.is_err());
    assert_eq!(disks.meta(1).sealed_at, Some(at(NOW)));
    ensure_active_meta(&disks.storage()).unwrap();
    assert_eq!(disks.meta(1).sealed_at, None);
    assert_eq!(
        disks.meta(2).archive,
        ArchiveState::Copied,
        "the target is not the active part"
    );
}

#[test]
fn an_active_part_that_is_fine_is_not_rewritten() {
    let disks = Disks::new();
    ensure_active_meta(&disks.storage()).unwrap();
    assert!(!disks.paths().config.join("part-1.json").exists());
}

#[test]
fn an_unreadable_part_file_of_the_active_part_is_an_error() {
    let disks = Disks::new();
    fs::write(disks.paths().config.join("part-1.json"), "{ nope").unwrap();
    assert!(ensure_active_meta(&disks.storage()).is_err());
}

#[cfg(unix)]
#[test]
fn a_link_named_like_a_part_is_never_copied() {
    let outside = tempfile::tempdir().unwrap();
    fs::write(outside.path().join("precious.jsonl"), "{}\n").unwrap();
    let disks = Disks::new();
    disks.standard_chats();
    std::os::unix::fs::symlink(
        outside.path().join("precious.jsonl"),
        disks
            .part_archive(1)
            .join("example_-1001/2026-12_009.jsonl"),
    )
    .unwrap();
    switch(&disks, 7).unwrap();
    assert!(
        !disks
            .part_archive(2)
            .join("example_-1001/2026-12_009.jsonl")
            .exists()
    );
}

#[test]
fn the_preflight_refuses_what_needs_no_stopped_collector() {
    let disks = Disks::new();
    disks.standard_chats();
    assert!(preflight(&disks.site(), 2).is_ok());
    assert!(matches!(
        preflight(&disks.site(), 1),
        Err(SwitchError::AlreadyActive(1))
    ));
    assert!(matches!(
        preflight(&disks.site(), 9),
        Err(SwitchError::UnknownPart(9))
    ));
    disks.set_meta_state(2, ArchiveState::Live);
    assert!(matches!(
        preflight(&disks.site(), 2),
        Err(SwitchError::PartInUse(2))
    ));
    assert!(tree(&disks.part_archive(2)).is_empty());
}

#[test]
fn every_refusal_has_its_own_code() {
    let codes = [
        SwitchError::UnknownPart(2).code(),
        SwitchError::PartOffline(2).code(),
        SwitchError::ForeignPart(2).code(),
        SwitchError::AlreadyActive(2).code(),
        SwitchError::SourceOffline(1).code(),
        SwitchError::PartInUse(2).code(),
        SwitchError::Unreadable(1).code(),
        SwitchError::ArchiveBusy.code(),
        SwitchError::Settings(String::new()).code(),
        SwitchError::Io(String::new()).code(),
        SwitchError::RegistryChanged.code(),
    ];
    let unique: std::collections::BTreeSet<_> = codes.iter().collect();
    assert_eq!(unique.len(), codes.len());
}

#[test]
fn a_registry_written_meanwhile_keeps_its_other_entries_and_only_the_archive_changes() {
    let disks = Disks::new();
    disks.standard_chats();
    let storage = disks.storage();
    let path = disks.paths().config.join("storage.toml");
    let outcome = run_with(&storage, 2, 7, at(NOW), &mut |reached| {
        if reached == Point::Sealed {
            let moved = Registry::read(&path)
                .unwrap()
                .unwrap()
                .with_active(Kind::Backups, 2)
                .unwrap();
            moved.write(&path).unwrap();
        }
        Ok(())
    });
    assert!(outcome.is_ok());
    let written = Registry::read(&path).unwrap().unwrap();
    assert_eq!(written.active.archive, 2);
    assert_eq!(
        written.active.backups, 2,
        "the backups' switch is not undone"
    );
}

#[test]
fn a_target_detached_meanwhile_is_not_made_active() {
    let disks = Disks::new();
    disks.standard_chats();
    let storage = disks.storage();
    let path = disks.paths().config.join("storage.toml");
    let outcome = run_with(&storage, 2, 7, at(NOW), &mut |reached| {
        if reached == Point::Sealed {
            let detached = Registry::read(&path)
                .unwrap()
                .unwrap()
                .with_attached(2, false, None)
                .unwrap();
            detached.write(&path).unwrap();
        }
        Ok(())
    });
    assert!(matches!(outcome, Err(SwitchError::RegistryChanged)));
    assert_eq!(Registry::read(&path).unwrap().unwrap().active.archive, 1);
}

#[test]
fn an_archive_moved_elsewhere_meanwhile_is_not_taken_back() {
    let disks = Disks::new();
    disks.standard_chats();
    disks.open_part(3, INSTALLATION);
    disks.write_registry(3, 1);
    let storage = disks.storage();
    let path = disks.paths().config.join("storage.toml");
    let outcome = run_with(&storage, 2, 7, at(NOW), &mut |reached| {
        if reached == Point::Sealed {
            Registry::read(&path)
                .unwrap()
                .unwrap()
                .with_active(Kind::Archive, 3)
                .unwrap()
                .write(&path)
                .unwrap();
        }
        Ok(())
    });
    assert!(matches!(outcome, Err(SwitchError::RegistryChanged)));
    assert_eq!(Registry::read(&path).unwrap().unwrap().active.archive, 3);
}

use jiff::Timestamp;
use pretty_assertions::assert_eq;
use proptest::prelude::*;
use serde_json::Value;

use super::*;

const KEYS: &str = include_str!("../../../../contracts/storage/keys.json");

fn at(text: &str) -> Timestamp {
    text.parse().unwrap()
}

fn entry(number: u32, attached: bool) -> PartEntry {
    PartEntry {
        number,
        host_path: format!("E:/homedeck-part-{number}"),
        opened_at: at("2027-03-02T14:20:41Z"),
        attached,
    }
}

fn registry_with_two() -> Registry {
    let mut registry = Registry::single();
    registry.installation = "inst-01".to_string();
    registry.parts[0].host_path = "C:/homedeck/data".to_string();
    registry.with_part(entry(2, true)).unwrap()
}

struct Disks {
    dir: tempfile::TempDir,
}

impl Disks {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        for folder in [
            "data/archive",
            "data/backups",
            "data/exports",
            "data/config",
            "parts",
        ] {
            std::fs::create_dir_all(dir.path().join(folder)).unwrap();
        }
        Self { dir }
    }

    fn storage(&self, registry: Registry) -> Storage {
        Storage::new(
            registry,
            PartDirs {
                archive: self.dir.path().join("data/archive"),
                backups: self.dir.path().join("data/backups"),
                exports: self.dir.path().join("data/exports"),
            },
            self.dir.path().join("parts"),
            self.dir.path().join("data/config").join(REGISTRY_FILE),
        )
    }

    fn open_part(&self, number: u32, installation: &str) {
        let root = self.dir.path().join("parts").join(number.to_string());
        for kind in Kind::ALL {
            std::fs::create_dir_all(root.join(kind.as_str())).unwrap();
        }
        PartMeta::new(number, installation, at("2027-03-02T14:20:41Z"))
            .write(&root.join(PART_FILE))
            .unwrap();
    }

    fn media(&self, part: u32, relative: &str) {
        let archive = match part {
            1 => self.dir.path().join("data/archive"),
            n => self
                .dir
                .path()
                .join("parts")
                .join(n.to_string())
                .join("archive"),
        };
        let path = archive.join(relative);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, b"audio").unwrap();
    }
}

#[test]
fn the_shared_part_key_cases_hold() {
    let cases: Value = serde_json::from_str(KEYS).unwrap();
    for case in cases["part_keys"]["valid"].as_array().unwrap() {
        let (part, key, text) = (
            u32::try_from(case["part"].as_u64().unwrap()).unwrap(),
            case["key"].as_str().unwrap(),
            case["text"].as_str().unwrap(),
        );
        assert_eq!(part_key(part, key), text);
        assert_eq!(parse_part_key(text), Ok((part, key)), "{text}");
    }
    for text in cases["part_keys"]["invalid"].as_array().unwrap() {
        let text = text.as_str().unwrap();
        assert_eq!(parse_part_key(text), Err(KeyError), "{text:?}");
    }
}

#[test]
fn the_shared_media_path_cases_hold() {
    let cases: Value = serde_json::from_str(KEYS).unwrap();
    for case in cases["media_paths"]["valid"].as_array().unwrap() {
        let (part, path, text) = (
            u32::try_from(case["part"].as_u64().unwrap()).unwrap(),
            case["path"].as_str().unwrap(),
            case["text"].as_str().unwrap(),
        );
        assert_eq!(media_path(part, path), text);
        assert_eq!(parse_media_path(text), Ok((part, path)), "{text}");
    }
    for text in cases["media_paths"]["invalid"].as_array().unwrap() {
        let text = text.as_str().unwrap();
        assert_eq!(parse_media_path(text), Err(KeyError), "{text:?}");
    }
}

proptest! {
    #[test]
    fn a_part_key_survives_the_round_trip(
        part in 1u32..=99,
        key in "[0-9]{4}-(0[1-9]|1[0-2])_[0-9]{3}(\\.jsonl)?",
    ) {
        let text = part_key(part, &key);
        prop_assert_eq!(parse_part_key(&text), Ok((part, key.as_str())));
    }

    #[test]
    fn a_media_path_survives_the_round_trip(
        part in 1u32..=99,
        folder in "[a-z]{1,8}_-?[0-9]{1,12}",
        file in "[a-z0-9_.-]{1,12}",
    ) {
        let relative = format!("{folder}/media/2026-12/{file}");
        let text = media_path(part, &relative);
        prop_assert_eq!(parse_media_path(&text), Ok((part, relative.as_str())));
    }

    #[test]
    fn whatever_parses_is_written_back_the_same_way(text in "\\PC{0,24}") {
        if let Ok((part, key)) = parse_part_key(&text) {
            prop_assert_eq!(part_key(part, key), text.clone());
        }
        if let Ok((part, path)) = parse_media_path(&text) {
            prop_assert_eq!(media_path(part, path), text);
        }
    }

    #[test]
    fn a_prefix_that_is_not_canonical_is_never_a_part(
        digits in "(0[0-9]{0,2}|1|[1-9][0-9]{2})",
        rest in "[a-z0-9]{1,6}",
    ) {
        let (key, path) = (format!("p{digits}:{rest}"), format!("p{digits}/{rest}"));
        prop_assert_eq!(parse_part_key(&key), Err(KeyError));
        prop_assert_eq!(parse_media_path(&path), Err(KeyError));
    }
}

const SAMPLE: &str = r#"
installation = "01JFX9ABCDEF"

[active]
archive = 2
backups = 2
exports = 1

[[part]]
number = 1
host_path = "C:/homedeck/data"
opened_at = "2026-12-21T06:11:07Z"
attached = true

[[part]]
number = 2
host_path = "E:/homedeck-part-2"
opened_at = "2027-03-02T14:20:41Z"
attached = true
"#;

#[test]
fn the_registry_of_the_design_is_read() {
    let registry = Registry::parse(SAMPLE).unwrap();
    assert_eq!(registry.installation, "01JFX9ABCDEF");
    assert_eq!(registry.active.of(Kind::Archive), 2);
    assert_eq!(registry.active.of(Kind::Exports), 1);
    assert_eq!(registry.parts.len(), 2);
    assert_eq!(registry.parts[1].host_path, "E:/homedeck-part-2");
    assert_eq!(registry.parts[1].opened_at, at("2027-03-02T14:20:41Z"));
    assert_eq!(registry.attached(), [1, 2]);
    assert_eq!(registry.next_number(), 3);
}

#[test]
fn a_written_registry_reads_back_equal_and_leaves_no_temporary_file() {
    let disks = Disks::new();
    let path = disks.dir.path().join("data/config").join(REGISTRY_FILE);
    let registry = registry_with_two().with_active(Kind::Archive, 2).unwrap();
    registry.write(&path).unwrap();
    assert_eq!(Registry::read(&path).unwrap(), Some(registry.clone()));
    registry
        .with_active(Kind::Archive, 1)
        .unwrap()
        .write(&path)
        .unwrap();
    assert_eq!(Registry::read(&path).unwrap().unwrap().active.archive, 1);
    let names: Vec<_> = std::fs::read_dir(path.parent().unwrap())
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(names, [REGISTRY_FILE]);
}

#[test]
fn a_missing_registry_is_one_part_active_for_everything() {
    let disks = Disks::new();
    let paths = DataPaths {
        archive: disks.dir.path().join("data/archive"),
        config: disks.dir.path().join("data/config"),
        exports: disks.dir.path().join("data/exports"),
        backups: disks.dir.path().join("data/backups"),
        models: disks.dir.path().join("data/models"),
        session: disks.dir.path().join("data/session"),
    };
    let storage = Storage::load_with(&paths, disks.dir.path().join("parts")).unwrap();
    assert_eq!(storage.online_parts(), [1]);
    for kind in Kind::ALL {
        assert_eq!(storage.active(kind), 1);
    }
    assert_eq!(storage.active_dir(Kind::Archive), paths.archive);
    assert_eq!(storage.active_dir(Kind::Backups), paths.backups);
    assert_eq!(storage.dirs(2), None);
}

#[test]
fn a_broken_registry_is_an_error_and_never_one_part() {
    let disks = Disks::new();
    let config = disks.dir.path().join("data/config");
    std::fs::write(config.join(REGISTRY_FILE), "this is = not [valid").unwrap();
    let paths = DataPaths {
        archive: disks.dir.path().join("data/archive"),
        config,
        exports: disks.dir.path().join("data/exports"),
        backups: disks.dir.path().join("data/backups"),
        models: disks.dir.path().join("data/models"),
        session: disks.dir.path().join("data/session"),
    };
    assert!(matches!(
        Storage::load_with(&paths, disks.dir.path().join("parts")),
        Err(StorageError::BadRegistry(_))
    ));
}

#[test]
fn a_registry_that_breaks_a_rule_is_refused() {
    type Spoil = fn(&mut Registry);
    let cases: [(&str, Spoil); 10] = [
        ("number zero", |r| r.parts[1].number = 0),
        ("number 100", |r| r.parts[1].number = 100),
        ("duplicate", |r| r.parts[1].number = 1),
        ("no part 1", |r| {
            r.parts.remove(0);
            r.active = Active {
                archive: 2,
                backups: 2,
                exports: 2,
            };
        }),
        ("active in an unknown part", |r| r.active.archive = 7),
        ("active in a detached part", |r| r.parts[1].attached = false),
        ("part 2 without a host path", |r| {
            r.parts[1].host_path.clear()
        }),
        ("a control character in the path", |r| {
            r.parts[1].host_path = "E:/a\nb".into()
        }),
        ("a bad installation", |r| r.installation = "a b".into()),
        ("a long installation", |r| r.installation = "a".repeat(65)),
    ];
    for (name, change) in cases {
        let mut registry = registry_with_two().with_active(Kind::Archive, 2).unwrap();
        change(&mut registry);
        assert!(registry.validate().is_err(), "{name}");
        assert!(registry.to_toml().is_err(), "{name}");
    }
}

#[test]
fn parts_are_listed_oldest_first_whatever_the_file_order() {
    let (head, parts) = SAMPLE.split_once("[[part]]").unwrap();
    let (one, two) = parts.split_once("[[part]]").unwrap();
    let reversed = format!("{head}[[part]]{two}[[part]]{one}");
    let registry = Registry::parse(&reversed).unwrap();
    let numbers: Vec<u32> = registry.parts.iter().map(|entry| entry.number).collect();
    assert_eq!(numbers, [1, 2]);
    assert_eq!(registry, Registry::parse(SAMPLE).unwrap());
}

#[test]
fn a_part_is_added_attached_and_detached_by_copy() {
    let base = Registry::single();
    let two = base.with_part(entry(2, true)).unwrap();
    assert_eq!(base.parts.len(), 1);
    assert_eq!(two.parts.len(), 2);
    assert!(matches!(
        two.with_part(entry(2, true)),
        Err(StorageError::PartExists(2))
    ));
    assert!(matches!(
        two.with_part(entry(100, true)),
        Err(StorageError::BadRegistry(_))
    ));
    let detached = two.with_attached(2, false, None).unwrap();
    assert_eq!(detached.attached(), [1]);
    let back = detached.with_attached(2, true, Some("F:/moved")).unwrap();
    assert_eq!(back.part(2).unwrap().host_path, "F:/moved");
    assert!(matches!(
        two.with_attached(9, true, None),
        Err(StorageError::UnknownPart(9))
    ));
}

#[test]
fn an_active_part_cannot_be_detached() {
    let registry = registry_with_two().with_active(Kind::Backups, 2).unwrap();
    assert!(matches!(
        registry.with_attached(2, false, None),
        Err(StorageError::PartActive(2, Kind::Backups))
    ));
    assert!(matches!(
        registry.with_attached(1, false, None),
        Err(StorageError::PartActive(1, Kind::Archive))
    ));
    let moved = registry
        .with_active(Kind::Archive, 2)
        .unwrap()
        .with_active(Kind::Exports, 2)
        .unwrap();
    assert!(moved.with_attached(1, false, None).is_ok());
}

#[test]
fn an_active_part_must_be_attached_and_known() {
    let registry = registry_with_two().with_attached(2, false, None).unwrap();
    assert!(matches!(
        registry.with_active(Kind::Archive, 2),
        Err(StorageError::NotAttached(2))
    ));
    assert!(matches!(
        registry.with_active(Kind::Archive, 5),
        Err(StorageError::UnknownPart(5))
    ));
}

#[test]
fn the_folders_of_a_part_come_from_its_number() {
    let disks = Disks::new();
    let storage = disks.storage(registry_with_two());
    let one = storage.dirs(1).unwrap();
    assert_eq!(one.archive, disks.dir.path().join("data/archive"));
    let two = storage.dirs(2).unwrap();
    assert_eq!(two.archive, disks.dir.path().join("parts/2/archive"));
    assert_eq!(two.backups, disks.dir.path().join("parts/2/backups"));
    assert_eq!(two.exports, disks.dir.path().join("parts/2/exports"));
    assert_eq!(storage.dirs(3), None);
    assert_eq!(storage.root_of(1), disks.dir.path().join("data"));
}

#[test]
fn a_part_is_online_when_attached_and_its_part_file_is_there() {
    let disks = Disks::new();
    let storage = disks.storage(registry_with_two());
    assert!(storage.is_online(1));
    assert!(!storage.is_online(2), "no part.json yet");
    assert!(!storage.is_online(3), "not in the registry");
    disks.open_part(2, "inst-01");
    assert!(storage.is_online(2));
    assert_eq!(storage.online_parts(), [1, 2]);
    assert!(storage.offline_parts().is_empty());
    let detached = disks.storage(registry_with_two().with_attached(2, false, None).unwrap());
    assert!(!detached.is_online(2));
    assert_eq!(detached.offline_parts(), [2]);
    assert_eq!(detached.online_dirs(Kind::Archive).len(), 1);
}

#[test]
fn part_one_is_offline_without_its_archive_even_when_the_data_folder_is_there() {
    let disks = Disks::new();
    let storage = disks.storage(Registry::single());
    assert!(storage.is_online(1));
    std::fs::remove_dir_all(disks.dir.path().join("data/archive")).unwrap();
    assert!(disks.dir.path().join("data/config").is_dir());
    assert!(!storage.is_online(1));
}

#[test]
fn the_active_folder_and_the_sealed_parts_follow_the_registry() {
    let disks = Disks::new();
    let registry = registry_with_two()
        .with_active(Kind::Archive, 2)
        .unwrap()
        .with_active(Kind::Backups, 2)
        .unwrap();
    let storage = disks.storage(registry);
    assert_eq!(
        storage.active_dir(Kind::Archive),
        disks.dir.path().join("parts/2/archive")
    );
    assert_eq!(
        storage.active_dir(Kind::Exports),
        disks.dir.path().join("data/exports")
    );
    assert!(storage.is_sealed(1, Kind::Archive));
    assert!(!storage.is_sealed(2, Kind::Archive));
    assert!(storage.is_sealed(2, Kind::Exports));
}

#[test]
fn a_disk_of_another_installation_is_refused() {
    let disks = Disks::new();
    let storage = disks.storage(registry_with_two());
    disks.open_part(2, "someone-else");
    assert!(matches!(
        storage.verify_part(2),
        Err(StorageError::ForeignPart { number: 2 })
    ));
    disks.open_part(2, "inst-01");
    assert_eq!(storage.verify_part(2).unwrap().number, 2);
    assert!(matches!(
        storage.verify_part(3),
        Err(StorageError::UnknownPart(3))
    ));
    let detached = disks.storage(registry_with_two().with_attached(2, false, None).unwrap());
    assert!(matches!(
        detached.verify_part(2),
        Err(StorageError::NotAttached(2))
    ));
}

#[test]
fn a_part_file_naming_another_number_is_refused() {
    let disks = Disks::new();
    let storage = disks.storage(registry_with_two());
    disks.open_part(3, "inst-01");
    std::fs::rename(
        disks.dir.path().join("parts/3/part.json"),
        disks.dir.path().join("parts/part3.json"),
    )
    .unwrap();
    disks.open_part(2, "inst-01");
    std::fs::copy(
        disks.dir.path().join("parts/part3.json"),
        disks.dir.path().join("parts/2/part.json"),
    )
    .unwrap();
    assert!(matches!(
        storage.verify_part(2),
        Err(StorageError::ForeignPart { number: 2 })
    ));
}

#[test]
fn the_part_file_round_trips_with_its_chats() {
    let disks = Disks::new();
    let path = disks.dir.path().join("part.json");
    let mut meta = PartMeta::new(2, "inst-01", at("2027-03-02T14:20:41Z"));
    meta.archive = ArchiveState::Copied;
    meta.sealed_at = Some(at("2027-06-01T00:00:00Z"));
    meta.chats.insert(
        -1001,
        ChatSpan {
            first_id: 5,
            last_id: 900,
            first_date: Some(at("2027-01-01T00:00:00Z")),
            last_date: None,
        },
    );
    meta.write(&path).unwrap();
    assert_eq!(PartMeta::read(&path).unwrap(), meta);
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains("\"archive\": \"copied\""));
    assert!(text.ends_with('\n'));
}

#[test]
fn a_part_file_that_is_not_json_is_invalid() {
    let disks = Disks::new();
    let path = disks.dir.path().join("part.json");
    std::fs::write(&path, "{ nope").unwrap();
    assert!(matches!(
        PartMeta::read(&path),
        Err(StorageError::Invalid { .. })
    ));
    assert!(matches!(
        PartMeta::read(&disks.dir.path().join("none.json")),
        Err(StorageError::Read { .. })
    ));
}

#[test]
fn only_a_part_that_holds_nothing_of_its_own_may_be_rewritten() {
    assert!(ArchiveState::Empty.is_rewritable());
    assert!(ArchiveState::Copying.is_rewritable());
    assert!(ArchiveState::Copied.is_rewritable());
    assert!(!ArchiveState::Live.is_rewritable());
}

#[test]
fn a_media_file_resolves_in_its_own_part() {
    let disks = Disks::new();
    disks.open_part(2, "inst-01");
    disks.media(1, "chat_-1001/media/2026-12/5.ogg");
    disks.media(2, "chat_-1001/media/2027-03/9.ogg");
    let storage = disks.storage(registry_with_two());
    let one = storage
        .resolve_media("chat_-1001/media/2026-12/5.ogg")
        .unwrap();
    assert!(one.starts_with(disks.dir.path().join("data/archive")));
    let two = storage
        .resolve_media("p2/chat_-1001/media/2027-03/9.ogg")
        .unwrap();
    assert!(two.starts_with(disks.dir.path().join("parts/2/archive")));
}

#[test]
fn a_media_file_of_a_part_that_is_not_online_waits() {
    let disks = Disks::new();
    disks.open_part(2, "inst-01");
    disks.media(2, "chat_-1001/media/2027-03/9.ogg");
    let detached = disks.storage(registry_with_two().with_attached(2, false, None).unwrap());
    assert_eq!(
        detached.resolve_media("p2/chat_-1001/media/2027-03/9.ogg"),
        Err(ResolveError::PartOffline(2))
    );
    std::fs::remove_file(disks.dir.path().join("parts/2/part.json")).unwrap();
    let unplugged = disks.storage(registry_with_two());
    assert_eq!(
        unplugged.resolve_media("p2/chat_-1001/media/2027-03/9.ogg"),
        Err(ResolveError::PartOffline(2))
    );
}

#[test]
fn a_media_path_of_an_unknown_part_or_a_bad_prefix_is_refused() {
    let disks = Disks::new();
    let storage = disks.storage(registry_with_two());
    assert_eq!(
        storage.resolve_media("p3/chat_1/media/x.ogg"),
        Err(ResolveError::UnknownPart(3))
    );
    for text in ["p1/chat_1/media/x.ogg", "p02/chat_1/media/x.ogg", "p2", ""] {
        assert_eq!(
            storage.resolve_media(text),
            Err(ResolveError::Malformed),
            "{text:?}"
        );
    }
}

#[test]
fn hostile_media_paths_are_refused_in_every_part() {
    let disks = Disks::new();
    disks.open_part(2, "inst-01");
    disks.media(1, "chat_1/media/5.ogg");
    disks.media(2, "chat_1/media/5.ogg");
    std::fs::write(disks.dir.path().join("secret"), b"s").unwrap();
    let storage = disks.storage(registry_with_two());
    for prefix in ["", "p2/"] {
        for path in [
            "../secret",
            "chat_1/../../secret",
            "/etc/passwd",
            "chat_1\\media\\5.ogg",
            "chat_1/media/5.ogg\u{0}",
            "chat_1/./media/5.ogg",
            "chat_1//media/5.ogg",
            "chat_1/media",
            "chat_1/media/missing.ogg",
        ] {
            let stored = format!("{prefix}{path}");
            assert!(storage.resolve_media(&stored).is_err(), "{stored:?}");
        }
        let good = format!("{prefix}chat_1/media/5.ogg");
        assert!(storage.resolve_media(&good).is_ok(), "{good}");
    }
}

#[test]
fn a_part_prefix_cannot_climb_out_of_the_parts_folder() {
    let disks = Disks::new();
    disks.open_part(2, "inst-01");
    std::fs::write(disks.dir.path().join("parts/2/outside.ogg"), b"s").unwrap();
    let storage = disks.storage(registry_with_two());
    assert!(storage.resolve_media("p2/../outside.ogg").is_err());
    assert!(storage.resolve_media("p2/outside.ogg").is_err());
}

#[cfg(unix)]
#[test]
fn a_link_on_the_way_or_as_the_file_is_never_followed_in_any_part() {
    let disks = Disks::new();
    disks.open_part(2, "inst-01");
    let outside = tempfile::tempdir().unwrap();
    std::fs::write(outside.path().join("stolen.ogg"), b"s").unwrap();
    for root in ["data/archive", "parts/2/archive"] {
        let archive = disks.dir.path().join(root);
        std::fs::create_dir_all(archive.join("chat_1/media")).unwrap();
        std::os::unix::fs::symlink(outside.path(), archive.join("chat_1/linked")).unwrap();
        std::os::unix::fs::symlink(
            outside.path().join("stolen.ogg"),
            archive.join("chat_1/media/5.ogg"),
        )
        .unwrap();
    }
    let storage = disks.storage(registry_with_two());
    for stored in [
        "chat_1/linked/stolen.ogg",
        "chat_1/media/5.ogg",
        "p2/chat_1/linked/stolen.ogg",
        "p2/chat_1/media/5.ogg",
    ] {
        assert!(storage.resolve_media(stored).is_err(), "{stored}");
    }
}

#[test]
fn kinds_are_named_by_their_folder() {
    for kind in Kind::ALL {
        assert_eq!(Kind::parse(kind.as_str()), Some(kind));
        assert_eq!(kind.to_string(), kind.as_str());
    }
    assert_eq!(Kind::parse("database"), None);
}

#[test]
fn part_one_keeps_its_file_beside_the_registry_and_is_live_without_one() {
    let disks = Disks::new();
    let storage = disks.storage(registry_with_two());
    assert_eq!(
        storage.meta_path(1),
        disks.dir.path().join("data/config").join(PART_ONE_FILE)
    );
    assert_eq!(
        storage.meta_path(2),
        disks.dir.path().join("parts/2").join(PART_FILE)
    );
    let meta = storage.read_meta(1).unwrap();
    assert_eq!(meta.number, 1);
    assert_eq!(meta.archive, ArchiveState::Live);
    assert_eq!(meta.installation, "inst-01");
    assert!(storage.verify_part(1).is_ok());

    let mut sealed = meta.clone();
    sealed.sealed_at = Some(at("2027-06-01T00:00:00Z"));
    storage.write_meta(&sealed).unwrap();
    assert_eq!(storage.read_meta(1).unwrap(), sealed);
}

#[test]
fn a_part_file_of_another_part_that_is_missing_stays_an_error() {
    let disks = Disks::new();
    let storage = disks.storage(registry_with_two());
    assert!(matches!(
        storage.read_meta(2),
        Err(StorageError::Read { .. })
    ));
}

#[test]
fn a_damaged_part_one_file_is_an_error_not_a_default() {
    let disks = Disks::new();
    let storage = disks.storage(registry_with_two());
    std::fs::write(storage.meta_path(1), "{ nope").unwrap();
    assert!(matches!(
        storage.read_meta(1),
        Err(StorageError::Invalid { .. })
    ));
}

#[test]
fn the_waiting_reason_is_the_one_the_python_services_write() {
    assert_eq!(PART_OFFLINE_REASON, "part_offline");
}

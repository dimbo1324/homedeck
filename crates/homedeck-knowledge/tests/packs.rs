//! Knowledge packs: made, moved out, exported, imported (also hostile ones), verified, mounted
//! and merged back.

mod support;

use std::fs;
use std::path::{Path, PathBuf};

use homedeck_archive::{ArchiveError, ArchiveFormat, ExtractLimits};
use homedeck_chats::Record;
use homedeck_chats::layout::{list_parts, packs_dir, trim_log_path};
use homedeck_chats::lock::ArchiveLock;
use homedeck_chats::reader::iter_part_records;
use homedeck_chats::state::load_state;
use homedeck_core::CancellationToken;
use homedeck_knowledge::index::{IndexBuilder, IndexReader, IndexWriter};
use homedeck_knowledge::packs::{
    DEFAULT_LIMITS, MountedPack, PackRegistry, PackSelection, PacksError, create_pack,
    export_and_remove, export_pack, import_pack, merge_back, move_out_period, pack_dir,
    pack_index_path, read_manifest, valid_pack_id, verify_pack,
};
use sha2::{Digest, Sha256};
use support::zipmaker::{Member, zip};
use support::{Archive, BANKS, NOW, WINE, at, message};

const CHUNK: u64 = 1_000_000;

fn live() -> Archive {
    let archive = Archive::new();
    let say =
        |chat, id, date: &str, text: &str| message(chat, id, &format!("{date}T10:00:00Z"), text);
    archive.append_messages(&[
        say(BANKS, 1, "2026-09-01", "september deposit one"),
        say(BANKS, 2, "2026-09-15", "september deposit two"),
        say(BANKS, 3, "2026-10-02", "october deposit three"),
        say(BANKS, 4, "2026-10-20", "october deposit four"),
        say(BANKS, 5, "2026-11-03", "november deposit five"),
        say(BANKS, 6, "2026-11-20", "november deposit six"),
        say(WINE, 1, "2026-09-05", "wine deposit"),
        say(WINE, 2, "2026-11-05", "wine november"),
    ]);
    archive
}

fn packs_root(archive: &Archive) -> PathBuf {
    packs_dir(&archive.root())
}

fn months(from: &str, to: &str) -> PackSelection {
    PackSelection {
        chats: Vec::new(),
        since_month: Some(from.to_string()),
        until_month: Some(to.to_string()),
    }
}

fn pack_of(archive: &Archive) -> (homedeck_knowledge::packs::PackManifest, PathBuf) {
    let root = packs_root(archive);
    let manifest = create_pack(
        &archive.root(),
        &root,
        "Autumn",
        &months("2026-09", "2026-10"),
        at(NOW),
    )
    .expect("created");
    let dir = pack_dir(&root, &manifest.id).expect("a dir");
    (manifest, dir)
}

fn parts_of(dir: &Path, folder: &str) -> Vec<String> {
    list_parts(&dir.join("archive").join(folder))
        .expect("parts")
        .iter()
        .map(|path| {
            path.file_name()
                .expect("name")
                .to_string_lossy()
                .into_owned()
        })
        .collect()
}

fn ids_in(folder: &Path) -> Vec<(i64, String)> {
    let mut found = Vec::new();
    for part in list_parts(folder).expect("parts") {
        for record in iter_part_records(&part).expect("records") {
            if let Record::Message(message) = record.expect("a record") {
                found.push((message.msg_id, message.text));
            }
        }
    }
    found.sort();
    found
}

fn folder_name(archive: &Archive, chat: i64) -> String {
    archive
        .folder(chat)
        .file_name()
        .expect("name")
        .to_string_lossy()
        .into_owned()
}

fn sha_line(rel: &str, data: &[u8]) -> String {
    let hash: String = Sha256::digest(data)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    format!("{hash}  {rel}\n")
}

fn index_pack(dir: &Path, index: &Path) -> IndexReader {
    let root = dir.join("archive");
    let mut writer = IndexWriter::open(index, &root).expect("opened");
    IndexBuilder::new(&mut writer, &root)
        .run_pass(at(NOW), &CancellationToken::new(), |_| {})
        .expect("indexed");
    drop(writer);
    IndexReader::open(index).expect("an index")
}

#[test]
fn a_pack_copies_whole_months_and_leaves_the_archive_alone() {
    let archive = live();
    let before = ids_in(&archive.folder(BANKS));
    let (manifest, dir) = pack_of(&archive);
    assert_eq!(manifest.title, "Autumn");
    assert_eq!(manifest.kind, "telegram-archive");
    assert_eq!(manifest.created_at, at(NOW));
    assert_eq!(manifest.since, at("2026-09-01T00:00:00Z"));
    assert_eq!(manifest.until, at("2026-11-01T00:00:00Z"));
    assert_eq!(manifest.records, 5);
    let chats: Vec<i64> = manifest.chats.iter().map(|chat| chat.chat_id).collect();
    assert_eq!(chats, [BANKS, WINE]);
    assert_eq!(
        parts_of(&dir, &folder_name(&archive, BANKS)),
        ["2026-09_001.jsonl", "2026-10_001.jsonl"]
    );
    assert_eq!(read_manifest(&dir).expect("read"), manifest);
    assert!(verify_pack(&dir).expect("verified").is_clean());
    assert_eq!(
        ids_in(&archive.folder(BANKS)),
        before,
        "the archive is only read"
    );

    let state = load_state(&dir.join("archive").join(folder_name(&archive, BANKS)))
        .expect("state")
        .expect("there");
    assert_eq!(state.chunks.len(), 2);
    assert_eq!(state.floor_id, 0);

    let chosen = create_pack(
        &archive.root(),
        &packs_root(&archive),
        "Banks, November",
        &PackSelection {
            chats: vec![BANKS],
            since_month: Some("2026-11".to_string()),
            until_month: None,
        },
        at(NOW),
    )
    .expect("created");
    assert_eq!((chosen.chats.len(), chosen.records), (1, 2));
    assert!(matches!(
        create_pack(
            &archive.root(),
            &packs_root(&archive),
            "None",
            &months("2030-01", "2030-02"),
            at(NOW)
        ),
        Err(PacksError::Nothing(_))
    ));
    assert!(
        create_pack(
            &archive.root(),
            &packs_root(&archive),
            "Bad",
            &months("nov", "dec"),
            at(NOW)
        )
        .is_err()
    );
}

#[test]
fn export_then_import_round_trips() {
    for (format, name) in [
        (ArchiveFormat::Zip, "pack.zip"),
        (ArchiveFormat::SevenZip, "pack.7z"),
    ] {
        let archive = live();
        let (manifest, dir) = pack_of(&archive);
        let live_index = index_pack(&dir, &archive.index_path().with_file_name("before.sqlite"));
        let wanted = live_index
            .search(
                &homedeck_knowledge::index::SearchRequest::new("deposit"),
                &support::context(),
            )
            .expect("found");

        let out = archive.root().parent().expect("home").join(name);
        let result = export_pack(&dir, &out, format, &CancellationToken::new()).expect("exported");
        assert_eq!(result.archive_path, out);
        fs::remove_dir_all(&dir).expect("removed");

        let imported = import_pack(
            &out,
            &packs_root(&archive),
            DEFAULT_LIMITS,
            &CancellationToken::new(),
        )
        .expect("imported");
        assert_eq!(imported, manifest);
        assert!(verify_pack(&dir).expect("verified").is_clean());
        let again = index_pack(&dir, &archive.index_path().with_file_name("after.sqlite"));
        let found = again
            .search(
                &homedeck_knowledge::index::SearchRequest::new("deposit"),
                &support::context(),
            )
            .expect("found");
        let ids = |page: &homedeck_knowledge::index::SearchPage| -> Vec<(i64, i64)> {
            page.hits
                .iter()
                .map(|hit| (hit.chat_id, hit.msg_id))
                .collect()
        };
        assert_eq!(ids(&found), ids(&wanted), "{name}: the same messages");
        assert_eq!(found.total, 5);

        assert!(matches!(
            import_pack(
                &out,
                &packs_root(&archive),
                DEFAULT_LIMITS,
                &CancellationToken::new()
            ),
            Err(PacksError::AlreadyExists(_))
        ));
        let leftovers: Vec<_> = fs::read_dir(packs_root(&archive))
            .expect("listed")
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| n.starts_with('.'))
            .collect();
        assert!(leftovers.is_empty(), "{leftovers:?}");
    }
}

fn nothing_was_imported(root: &Path) {
    let names: Vec<String> = fs::read_dir(root)
        .map(|entries| {
            entries
                .flatten()
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default();
    assert!(names.is_empty(), "left behind: {names:?}");
}

#[test]
fn import_refuses_entries_outside_the_pack() {
    let home = tempfile::tempdir().expect("home");
    let root = home.path().join("packs");
    for hostile in [
        "../escaped.txt",
        "archive/../../escaped.txt",
        "/escaped.txt",
        "C:/escaped.txt",
        "..\\escaped.txt",
    ] {
        let bytes = zip(&[
            Member::file("pack.toml", b"x"),
            Member::file(hostile, b"owned"),
        ]);
        let archive = home.path().join("hostile.zip");
        fs::write(&archive, bytes).expect("written");
        let outcome = import_pack(&archive, &root, DEFAULT_LIMITS, &CancellationToken::new());
        assert!(outcome.is_err(), "{hostile} was accepted");
        assert!(
            !home.path().join("escaped.txt").exists(),
            "{hostile} escaped"
        );
        assert!(!root.parent().expect("parent").join("escaped.txt").exists());
        nothing_was_imported(&root);
    }
}

#[test]
fn a_manifest_cannot_name_a_path_as_its_id() {
    let archive = live();
    let (manifest, dir) = pack_of(&archive);
    let home = archive.root().parent().expect("home").to_path_buf();
    let text = fs::read_to_string(dir.join("pack.toml")).expect("read");
    let forged = text.replace(&manifest.id, "../evil");
    let mut members = vec![Member::file("pack.toml", forged.as_bytes())];
    let mut checksums = sha_line("pack.toml", forged.as_bytes());
    let folder = folder_name(&archive, BANKS);
    for part in parts_of(&dir, &folder) {
        let rel = format!("archive/{folder}/{part}");
        let data = fs::read(dir.join(&rel)).expect("read");
        checksums.push_str(&sha_line(&rel, &data));
        members.push(Member::file(
            Box::leak(rel.into_boxed_str()),
            Box::leak(data.into_boxed_slice()),
        ));
    }
    members.push(Member::file("checksums.sha256", checksums.as_bytes()));
    let path = home.join("forged.zip");
    fs::write(&path, zip(&members)).expect("written");
    let root = home.join("elsewhere");
    let error =
        import_pack(&path, &root, DEFAULT_LIMITS, &CancellationToken::new()).expect_err("refused");
    assert!(matches!(error, PacksError::BadId(_)), "{error}");
    assert!(!home.join("evil").exists());
    nothing_was_imported(&root);
}

#[test]
fn import_refuses_links() {
    let home = tempfile::tempdir().expect("home");
    let root = home.path().join("packs");
    let archive = home.path().join("linked.zip");
    for hostile in [
        Member::link("archive/x/state.json", "/etc/passwd"),
        Member::link("notes/n.md", "../../outside"),
        Member::reparse_point("notes/junction.md"),
    ] {
        fs::write(&archive, zip(&[Member::file("pack.toml", b"x"), hostile])).expect("written");
        let error = import_pack(&archive, &root, DEFAULT_LIMITS, &CancellationToken::new())
            .expect_err("refused");
        assert!(
            matches!(&error, PacksError::Unsafe(text) if text.contains("link")),
            "{error}"
        );
        nothing_was_imported(&root);
    }
}

#[cfg(unix)]
#[test]
fn a_link_inside_a_pack_folder_is_refused_not_followed() {
    let archive = live();
    let (_, dir) = pack_of(&archive);
    std::os::unix::fs::symlink("/etc/hostname", dir.join("notes_link")).expect("linked");
    assert!(matches!(verify_pack(&dir), Err(PacksError::Unsafe(_))));
    assert!(
        export_pack(
            &dir,
            &dir.with_extension("zip"),
            ArchiveFormat::Zip,
            &CancellationToken::new()
        )
        .is_err()
    );
}

#[test]
fn a_stray_file_or_a_wrong_layout_is_refused() {
    let archive = live();
    let (_, dir) = pack_of(&archive);
    let home = archive.root().parent().expect("home").to_path_buf();
    let valid = home.join("valid.zip");
    export_pack(&dir, &valid, ArchiveFormat::Zip, &CancellationToken::new()).expect("exported");

    fs::write(dir.join("README.txt"), "hello").expect("written");
    let mut checksums = fs::read_to_string(dir.join("checksums.sha256")).expect("read");
    checksums.push_str(&sha_line("README.txt", b"hello"));
    fs::write(dir.join("checksums.sha256"), checksums).expect("written");
    let stray = home.join("stray.zip");
    export_pack(&dir, &stray, ArchiveFormat::Zip, &CancellationToken::new()).expect("exported");
    let root = home.join("elsewhere");
    let error =
        import_pack(&stray, &root, DEFAULT_LIMITS, &CancellationToken::new()).expect_err("refused");
    assert!(
        matches!(&error, PacksError::Unsafe(text) if text.contains("README.txt")),
        "{error}"
    );
    nothing_was_imported(&root);
    assert!(import_pack(&valid, &root, DEFAULT_LIMITS, &CancellationToken::new()).is_ok());
}

#[test]
fn import_enforces_size_and_count_limits() {
    let archive = live();
    let (_, dir) = pack_of(&archive);
    let home = archive.root().parent().expect("home").to_path_buf();
    let out = home.join("pack.zip");
    export_pack(&dir, &out, ArchiveFormat::Zip, &CancellationToken::new()).expect("exported");
    let root = home.join("elsewhere");
    for limits in [
        ExtractLimits {
            max_entries: 3,
            ..DEFAULT_LIMITS
        },
        ExtractLimits {
            max_entry_bytes: 20,
            ..DEFAULT_LIMITS
        },
        ExtractLimits {
            max_total_bytes: 200,
            ..DEFAULT_LIMITS
        },
        ExtractLimits {
            max_depth: 2,
            ..DEFAULT_LIMITS
        },
    ] {
        let error =
            import_pack(&out, &root, limits, &CancellationToken::new()).expect_err("refused");
        assert!(
            matches!(
                error,
                PacksError::Archive(
                    ArchiveError::ExtractionTooLarge { .. } | ArchiveError::UnsafeMemberPath { .. }
                )
            ),
            "{error}"
        );
        nothing_was_imported(&root);
    }
    assert!(import_pack(&out, &root, DEFAULT_LIMITS, &CancellationToken::new()).is_ok());
}

#[test]
fn verify_reports_changed_and_missing_files() {
    let archive = live();
    let (_, dir) = pack_of(&archive);
    let folder = folder_name(&archive, BANKS);
    let first = dir.join("archive").join(&folder).join("2026-09_001.jsonl");
    let second = dir.join("archive").join(&folder).join("2026-10_001.jsonl");
    let clean = verify_pack(&dir).expect("verified");
    assert!(clean.is_clean() && clean.matched.len() >= 5, "{clean:?}");

    let mut bytes = fs::read(&first).expect("read");
    bytes[10] ^= 1;
    fs::write(&first, bytes).expect("written");
    fs::remove_file(&second).expect("removed");
    fs::write(dir.join("extra.bin"), "x").expect("written");
    let report = verify_pack(&dir).expect("verified");
    assert_eq!(
        report.changed,
        [format!("archive/{folder}/2026-09_001.jsonl")]
    );
    assert_eq!(
        report.missing,
        [format!("archive/{folder}/2026-10_001.jsonl")]
    );
    assert_eq!(report.unlisted, ["extra.bin"]);
    assert!(!report.is_clean());
    assert!(!report.matched.is_empty());

    let refused = export_pack(
        &dir,
        &dir.with_extension("zip"),
        ArchiveFormat::Zip,
        &CancellationToken::new(),
    );
    assert!(matches!(
        refused,
        Err(PacksError::Mismatch {
            changed: 1,
            missing: 1,
            unlisted: 1
        })
    ));
}

#[test]
fn move_out_raises_the_floor_and_logs_it() {
    let archive = live();
    let lock = ArchiveLock::acquire(&archive.root()).expect("locked");
    let report =
        move_out_period(&lock, "Before November", &[BANKS], "2026-11", at(NOW)).expect("moved");
    assert_eq!(report.manifest.records, 4);
    assert_eq!(report.moved.len(), 2, "two parts left the archive");
    assert!(report.moved.iter().all(|(chat, _)| *chat == BANKS));
    assert!(verify_pack(&report.pack_dir).expect("verified").is_clean());

    let folder = archive.folder(BANKS);
    let names: Vec<String> = list_parts(&folder)
        .expect("parts")
        .iter()
        .map(|p| p.file_name().expect("name").to_string_lossy().into_owned())
        .collect();
    assert_eq!(names, ["2026-11_001.jsonl"]);
    let state = load_state(&folder).expect("state").expect("there");
    assert_eq!(state.floor_id, 5, "the first message that is left");
    assert_eq!(state.floor_reason.as_deref(), Some("packed"));
    assert_eq!(state.chunks.keys().collect::<Vec<_>>(), ["2026-11_001"]);
    assert_eq!(report.floors, [(BANKS, 5)]);

    let wine = load_state(&archive.folder(WINE))
        .expect("state")
        .expect("there");
    assert_eq!(
        (wine.floor_id, wine.chunks.len()),
        (0, 2),
        "another chat is not touched"
    );

    let log = fs::read_to_string(trim_log_path(&archive.root())).expect("a log");
    let lines: Vec<&str> = log.lines().collect();
    assert_eq!(lines.len(), 1);
    assert!(
        lines[0].contains("\"kind\": \"packed\"") && lines[0].contains("\"reason\": \"packed\""),
        "{log}"
    );
    assert!(lines[0].contains("2026-09_001") && lines[0].contains("2026-10_001"));
    assert!(
        lines[0].contains(&format!("\"chat_id\": {BANKS}")) && lines[0].contains("\"records\": 4")
    );

    archive.index();
    assert_eq!(archive.found("deposit chat:banks"), [6, 5]);
    let outside = index_pack(
        &report.pack_dir,
        &archive.index_path().with_file_name("pack.sqlite"),
    );
    let page = outside
        .search(
            &homedeck_knowledge::index::SearchRequest::new("deposit chat:banks"),
            &support::context(),
        )
        .expect("found");
    assert_eq!(page.total, 4);
}

#[test]
fn move_out_refuses_what_is_not_a_month_and_what_is_empty() {
    let archive = live();
    let lock = ArchiveLock::acquire(&archive.root()).expect("locked");
    assert!(move_out_period(&lock, "x", &[], "nov", at(NOW)).is_err());
    assert!(matches!(
        move_out_period(&lock, "x", &[], "2026-09", at(NOW)),
        Err(PacksError::Nothing(_))
    ));
    assert!(!trim_log_path(&archive.root()).exists());
}

#[test]
fn merge_back_keeps_known_ids() {
    let archive = live();
    let (_, dir) = pack_of(&archive);
    let folder = archive.folder(BANKS);

    let lock = ArchiveLock::acquire(&archive.root()).expect("locked");
    archive
        .writer(BANKS, CHUNK)
        .write_month(
            &archive.state(BANKS),
            "2026-09",
            &[
                message(
                    BANKS,
                    1,
                    "2026-09-01T10:00:00Z",
                    "the archive's own wording",
                ),
                message(BANKS, 7, "2026-09-20T10:00:00Z", "only in the archive"),
            ],
        )
        .expect("rewritten");
    let report = merge_back(&lock, &dir, CHUNK, at(NOW)).expect("merged");
    assert_eq!(report.added, 1, "only id 2 was unknown: {report:?}");
    let all = ids_in(&folder);
    let text = |id: i64| {
        all.iter()
            .find(|(known, _)| *known == id)
            .map(|(_, text)| text.as_str())
    };
    assert_eq!(
        text(1),
        Some("the archive's own wording"),
        "a known id keeps the archive's version"
    );
    assert_eq!(text(2), Some("september deposit two"));
    assert_eq!(text(3), Some("october deposit three"));
    assert_eq!(text(7), Some("only in the archive"));
    assert_eq!(
        all.iter().filter(|(id, _)| *id == 1).count(),
        1,
        "no copy of a known id"
    );
    drop(lock);
    archive.index();
    assert_eq!(archive.found("deposit chat:banks"), [6, 5, 4, 3, 2]);
}

#[test]
fn merge_back_lowers_the_floor_only_when_the_months_adjoin() {
    let archive = live();
    let lock = ArchiveLock::acquire(&archive.root()).expect("locked");
    let moved = move_out_period(&lock, "Autumn", &[BANKS], "2026-11", at(NOW)).expect("moved");
    let folder = archive.folder(BANKS);
    assert_eq!(
        load_state(&folder).expect("state").expect("there").floor_id,
        5
    );
    let report = merge_back(&lock, &moved.pack_dir, CHUNK, at(NOW)).expect("merged");
    assert_eq!(report.floors_lowered, [BANKS]);
    let state = load_state(&folder).expect("state").expect("there");
    assert_eq!(
        state.floor_id, 1,
        "down to the oldest message that came back"
    );
    assert_eq!(ids_in(&folder).len(), 6);

    let gap = live();
    let lock = ArchiveLock::acquire(&gap.root()).expect("locked");
    let early = create_pack(
        &gap.root(),
        &packs_root(&gap),
        "Early",
        &months("2026-09", "2026-09"),
        at(NOW),
    )
    .expect("created");
    let mut state = load_state(&gap.folder(BANKS))
        .expect("state")
        .expect("there");
    for key in ["2026-09_001", "2026-10_001"] {
        state.chunks.remove(key);
        fs::remove_file(gap.folder(BANKS).join(format!("{key}.jsonl"))).expect("removed");
    }
    state.floor_id = 5;
    homedeck_chats::state::save_state(&gap.folder(BANKS), &state).expect("saved");
    let report = merge_back(
        &lock,
        &pack_dir(&packs_root(&gap), &early.id).expect("dir"),
        CHUNK,
        at(NOW),
    )
    .expect("merged");
    assert!(
        report.floors_lowered.is_empty(),
        "October is missing between them"
    );
    assert_eq!(
        load_state(&gap.folder(BANKS))
            .expect("state")
            .expect("there")
            .floor_id,
        5
    );
    assert_eq!(ids_in(&gap.folder(BANKS)).len(), 4);
}

#[test]
fn a_pack_made_elsewhere_is_merged_into_an_empty_archive() {
    let archive = live();
    let (_, dir) = pack_of(&archive);
    let fresh = Archive::new();
    let lock = ArchiveLock::acquire(&fresh.root()).expect("locked");
    merge_back(&lock, &dir, CHUNK, at(NOW)).expect("merged");
    drop(lock);
    fresh.index();
    assert_eq!(fresh.found("deposit chat:banks_uy"), [4, 3, 2, 1]);
    assert_eq!(fresh.reader().chats().expect("chats").len(), 2);
}

#[test]
fn export_and_remove_deletes_the_pack_only_after_the_archive_checks_out() {
    let archive = live();
    let (manifest, dir) = pack_of(&archive);
    let out = archive.root().parent().expect("home").join("autumn.zip");
    export_and_remove(
        &packs_root(&archive),
        &manifest.id,
        &out,
        ArchiveFormat::Zip,
        DEFAULT_LIMITS,
        &CancellationToken::new(),
    )
    .expect("exported");
    assert!(!dir.exists() && out.is_file());
    let imported = import_pack(
        &out,
        &packs_root(&archive),
        DEFAULT_LIMITS,
        &CancellationToken::new(),
    )
    .expect("imported");
    assert_eq!(imported.id, manifest.id);

    assert!(matches!(
        export_and_remove(
            &packs_root(&archive),
            "nope",
            &out,
            ArchiveFormat::Zip,
            DEFAULT_LIMITS,
            &CancellationToken::new()
        ),
        Err(PacksError::NoSuchPack(_))
    ));
    let rar = export_and_remove(
        &packs_root(&archive),
        &manifest.id,
        &out,
        ArchiveFormat::Rar,
        DEFAULT_LIMITS,
        &CancellationToken::new(),
    );
    assert!(matches!(rar, Err(PacksError::Format(_))));
    assert!(dir.is_dir(), "a failed export deletes nothing");
}

#[test]
fn pack_ids_are_uuids_or_plain_slugs_and_never_paths() {
    for good in [
        "a3f5c2d0-1b2c-4d3e-8f4a-0123456789ab",
        "uruguay-banks_2024",
        "x",
    ] {
        assert!(valid_pack_id(good), "{good}");
    }
    for bad in [
        "",
        "../x",
        "a/b",
        "a\\b",
        "A",
        ".hidden",
        "-x",
        "a b",
        "x.sqlite",
        &"a".repeat(65),
        "c:",
    ] {
        assert!(!valid_pack_id(bad), "{bad}");
        assert!(
            pack_dir(Path::new("packs"), bad).is_err() || bad.is_empty() && false,
            "{bad}"
        );
    }
    assert!(pack_index_path(Path::new("data"), "../x").is_err());
}

#[test]
fn mounting_and_unmounting_touch_the_registry_and_the_index_only() {
    let archive = live();
    let (manifest, dir) = pack_of(&archive);
    let settings = tempfile::tempdir().expect("settings");
    let data = tempfile::tempdir().expect("data");

    let mut registry = PackRegistry::open(settings.path()).expect("opened");
    assert!(registry.mounted().is_empty());
    let mounted = registry.mount(&dir).expect("mounted");
    assert_eq!(
        (mounted.id.as_str(), mounted.title.as_str()),
        (manifest.id.as_str(), "Autumn")
    );
    registry.mount(&dir).expect("mounted again");
    registry.save().expect("saved");

    let reopened = PackRegistry::open(settings.path()).expect("reopened");
    assert_eq!(
        reopened.mounted(),
        [MountedPack {
            id: manifest.id.clone(),
            title: "Autumn".to_string(),
            path: dir.clone()
        }]
    );

    let index = pack_index_path(data.path(), &manifest.id).expect("a path");
    fs::create_dir_all(index.parent().expect("parent")).expect("created");
    index_pack(&dir, &index);
    assert!(index.is_file());

    let mut registry = reopened;
    assert!(
        registry
            .unmount(&manifest.id, data.path())
            .expect("unmounted")
    );
    assert!(
        !registry
            .unmount(&manifest.id, data.path())
            .expect("unmounted")
    );
    registry.save().expect("saved");
    assert!(!index.exists(), "the index is forgotten");
    assert!(
        dir.join("pack.toml").is_file() && verify_pack(&dir).expect("verified").is_clean(),
        "the files stay"
    );
    assert!(
        PackRegistry::open(settings.path())
            .expect("opened")
            .mounted()
            .is_empty()
    );

    let other = settings.path().join("somewhere");
    fs::create_dir_all(&other).expect("created");
    assert!(
        PackRegistry::open(settings.path())
            .expect("opened")
            .mount(&other)
            .is_err()
    );
    let renamed = dir.with_file_name("renamed");
    fs::rename(&dir, &renamed).expect("renamed");
    assert!(
        PackRegistry::open(settings.path())
            .expect("opened")
            .mount(&renamed)
            .is_err(),
        "a folder is named after its id"
    );
}

#[test]
fn a_hand_edited_registry_cannot_smuggle_a_path_as_an_id() {
    let settings = tempfile::tempdir().expect("settings");
    let folder = settings.path().join("knowledge");
    fs::create_dir_all(&folder).expect("created");
    fs::write(
        folder.join("packs.toml"),
        "[[pack]]\nid = \"../../etc\"\npath = \"/x\"\n\n[[pack]]\nid = \"fine-one\"\npath = \"/y\"\n",
    )
    .expect("written");
    let registry = PackRegistry::open(settings.path()).expect("opened");
    let ids: Vec<String> = registry.mounted().into_iter().map(|pack| pack.id).collect();
    assert_eq!(ids, ["fine-one"]);
}

fn moved_out_and_mounted() -> (Archive, PathBuf, tempfile::TempDir, tempfile::TempDir) {
    let archive = live();
    let lock = ArchiveLock::acquire(&archive.root()).expect("locked");
    let moved = move_out_period(&lock, "Autumn out", &[BANKS], "2026-11", at(NOW)).expect("moved");
    drop(lock);
    archive.index();
    let settings = tempfile::tempdir().expect("settings");
    let data = tempfile::tempdir().expect("data");
    let mut registry = PackRegistry::open(settings.path()).expect("opened");
    registry.mount(&moved.pack_dir).expect("mounted");
    registry.save().expect("saved");
    (archive, moved.pack_dir, settings, data)
}

fn over_everything(
    archive: &Archive,
    settings: &Path,
    data: &Path,
) -> homedeck_knowledge::packs::OverEverything {
    homedeck_knowledge::packs::toolbox_over_everything(
        &archive.index_path(),
        settings,
        data,
        at(NOW),
        &CancellationToken::new(),
    )
    .expect("opened")
}

fn ask(everything: &homedeck_knowledge::packs::OverEverything, query: &str) -> Vec<(i64, i64)> {
    everything
        .sources
        .search_with(
            &homedeck_knowledge::index::SearchRequest::new(query),
            &homedeck_knowledge::index::SearchOptions::default(),
            &support::context(),
        )
        .expect("searched")
        .hits
        .iter()
        .map(|hit| (hit.chat_id, hit.msg_id))
        .collect()
}

#[test]
fn a_message_that_lives_only_in_a_mounted_pack_is_found_and_the_pack_is_refreshed_each_time() {
    let (archive, dir, settings, data) = moved_out_and_mounted();
    assert!(
        archive.found("september chat:banks").is_empty(),
        "the live archive no longer has it"
    );

    let everything = over_everything(&archive, settings.path(), data.path());
    assert!(everything.skipped.is_empty(), "{:?}", everything.skipped);
    assert_eq!(everything.sources.len(), 2);
    assert_eq!(ask(&everything, "september"), [(BANKS, 2), (BANKS, 1)]);
    assert_eq!(
        ask(&everything, "november deposit").len(),
        2,
        "and the live one is still searched"
    );

    let id = read_manifest(&dir).expect("manifest").id;
    assert!(pack_index_path(data.path(), &id).expect("path").is_file());

    let folder = dir.join("archive").join(folder_name(&archive, BANKS));
    let state = load_state(&folder).expect("state").expect("there");
    homedeck_chats::writer::ChunkWriter::new(
        &folder,
        CHUNK,
        homedeck_chats::writer::FixedClock(at(NOW)),
    )
    .append(
        &state,
        &[Record::Message(message(
            BANKS,
            99,
            "2026-10-25T10:00:00Z",
            "a late october arrival",
        ))],
    )
    .expect("appended");
    assert!(
        ask(&everything, "late october").is_empty(),
        "an answer already made does not change"
    );
    let again = over_everything(&archive, settings.path(), data.path());
    assert_eq!(ask(&again, "late october"), [(BANKS, 99)]);
}

#[test]
fn a_mounted_pack_whose_folder_is_gone_is_skipped_and_named() {
    let (archive, dir, settings, data) = moved_out_and_mounted();
    let id = read_manifest(&dir).expect("manifest").id;
    let away = dir.with_file_name("on-the-flash-drive");
    fs::rename(&dir, &away).expect("moved away");
    let everything = over_everything(&archive, settings.path(), data.path());
    assert_eq!(everything.sources.len(), 1);
    assert_eq!(everything.skipped.len(), 1);
    assert_eq!(everything.skipped[0].id, id);
    assert!(
        everything.skipped[0].reason.contains("not there"),
        "{:?}",
        everything.skipped
    );
    assert_eq!(ask(&everything, "november deposit").len(), 2);

    let mut registry = PackRegistry::open(settings.path()).expect("opened");
    assert_eq!(registry.mounted().len(), 1, "it stays mounted");
    registry.unmount(&id, data.path()).expect("unmounted");
    registry.save().expect("saved");
    assert!(
        over_everything(&archive, settings.path(), data.path())
            .skipped
            .is_empty()
    );
}

#[test]
fn with_nothing_mounted_everything_is_just_the_live_archive() {
    let archive = live();
    archive.index();
    let (settings, data) = (
        tempfile::tempdir().expect("s"),
        tempfile::tempdir().expect("d"),
    );
    let everything = over_everything(&archive, settings.path(), data.path());
    assert!(everything.skipped.is_empty() && everything.sources.len() == 1);
    assert_eq!(ask(&everything, "wine").len(), 2);
    assert!(
        !settings.path().join("knowledge").exists(),
        "reading creates nothing"
    );
}

#[test]
fn the_preview_of_a_move_out_names_what_would_go_and_changes_nothing() {
    let archive = live();
    let before = ids_in(&archive.folder(BANKS));
    let preview = homedeck_knowledge::packs::preview_move_out(&archive.root(), &[], "2026-11")
        .expect("previewed");
    let summary: Vec<(i64, usize, u64)> = preview
        .iter()
        .map(|chat| (chat.chat_id, chat.parts, chat.records))
        .collect();
    assert_eq!(summary, [(BANKS, 2, 4), (WINE, 1, 1)]);
    assert!(preview.iter().all(|chat| chat.bytes > 0));
    let only = homedeck_knowledge::packs::preview_move_out(&archive.root(), &[WINE], "2026-09")
        .expect("previewed");
    assert!(only.is_empty());
    assert!(homedeck_knowledge::packs::preview_move_out(&archive.root(), &[], "nov").is_err());
    assert_eq!(ids_in(&archive.folder(BANKS)), before);
    assert!(!packs_root(&archive).exists());
    assert!(!trim_log_path(&archive.root()).exists());
}

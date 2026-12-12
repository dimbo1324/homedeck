use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use homedeck_chats::{MediaInfo, MessageRecord, Record, UtcSeconds};

use super::fakes::*;
use crate::media::{MediaDownloader, STAGING_DIR, clean_staging};
use crate::registry::Registry;

const ID: i64 = 5;

fn with_media(kind: &str, size: Option<i64>, name: &str) -> MessageRecord {
    let mut record = message(CHAT, ID, t0() + ID, "with a file");
    record.media = Some(MediaInfo {
        kind: kind.to_string(),
        mime: Some("application/octet-stream".to_string()),
        size,
        file_name: Some(name.to_string()),
        ..MediaInfo::default()
    });
    record
}

struct Case {
    h: Harness,
    downloader: MediaDownloader<ScriptedGateway>,
    folder: PathBuf,
}

fn case(record: &MessageRecord) -> Case {
    let h = harness(|settings, _| {
        settings.media.enabled = true;
        settings.media.types = vec!["photo".to_string(), "document".to_string()];
        settings.media.max_file_mb = 1;
    });
    let folder = seed(
        &h,
        CHAT,
        "Alpha",
        std::slice::from_ref(record),
        "live",
        true,
    );
    h.gateway.set_messages(CHAT, vec![record.clone()]);
    let registry = Rc::new(Registry::default());
    registry.add(h.worker(CHAT, "Alpha"));
    let downloader = MediaDownloader::new(Rc::clone(&h.env), registry, Rc::new(Cell::new(false)));
    Case {
        h,
        downloader,
        folder,
    }
}

fn month_dir(folder: &Path) -> PathBuf {
    folder.join("media").join("2026-12")
}

fn files_in(path: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(path)
        .map(|entries| {
            entries
                .flatten()
                .map(|entry| entry.file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default();
    names.sort();
    names
}

fn staging(folder: &Path) -> Vec<String> {
    files_in(&folder.join("media").join(STAGING_DIR))
}

fn saved_records(folder: &Path) -> Vec<String> {
    records_of(folder)
        .into_iter()
        .filter_map(|record| match record {
            Record::MediaSaved(saved) => Some(saved.file),
            _ => None,
        })
        .collect()
}

#[test]
fn a_complete_download_is_published_and_recorded() {
    run(async {
        let mut case = case(&with_media("photo", Some(1000), "pic.jpg"));
        case.h.gateway.script_download(
            CHAT,
            ID,
            DownloadScript {
                chunks: vec![vec![1; 600], vec![2; 400]],
                honours_limit: true,
                ..DownloadScript::default()
            },
        );
        assert!(case.downloader.download_next().await);
        assert_eq!(files_in(&month_dir(&case.folder)), ["5.jpg"]);
        assert_eq!(
            std::fs::metadata(month_dir(&case.folder).join("5.jpg"))
                .expect("a file")
                .len(),
            1000
        );
        assert_eq!(saved_records(&case.folder), ["media/2026-12/5.jpg"]);
        assert!(staging(&case.folder).is_empty());
        assert!(
            !case.downloader.download_next().await,
            "nothing is left to fetch"
        );
    });
}

#[test]
fn a_download_over_the_limit_is_aborted_and_the_staging_file_removed() {
    run(async {
        // The message says 500 KB; the gateway streams three times 600 KB and does not stop.
        let mut case = case(&with_media("document", Some(500_000), "big.pdf"));
        case.h.gateway.script_download(
            CHAT,
            ID,
            DownloadScript {
                chunks: vec![vec![0; 600_000]; 3],
                honours_limit: false,
                ..DownloadScript::default()
            },
        );
        assert!(case.downloader.download_next().await);
        assert!(
            files_in(&month_dir(&case.folder)).is_empty(),
            "nothing became visible"
        );
        assert!(
            staging(&case.folder).is_empty(),
            "the staging file was removed"
        );
        assert!(saved_records(&case.folder).is_empty());
        assert!(
            !case.downloader.download_next().await,
            "an oversized file is not tried again"
        );
    });
}

#[test]
fn an_unknown_size_is_not_treated_as_small() {
    run(async {
        let mut case = case(&with_media("document", None, "mystery.zip"));
        case.h.gateway.script_download(
            CHAT,
            ID,
            DownloadScript {
                chunks: vec![vec![0; 100]],
                honours_limit: true,
                ..DownloadScript::default()
            },
        );
        assert!(!case.downloader.download_next().await);
        assert_eq!(case.h.gateway.count("download_media"), 0);
        assert!(files_in(&month_dir(&case.folder)).is_empty());
    });
}

#[test]
fn a_size_that_grew_since_it_was_archived_is_not_trusted() {
    run(async {
        let mut case = case(&with_media("document", Some(1_000), "grew.zip"));
        let mut now = with_media("document", Some(5_000_000), "grew.zip");
        now.text = "with a file".to_string();
        case.h.gateway.set_messages(CHAT, vec![now]);
        case.h.gateway.script_download(
            CHAT,
            ID,
            DownloadScript {
                chunks: vec![vec![0; 100]],
                honours_limit: true,
                ..DownloadScript::default()
            },
        );
        assert!(case.downloader.download_next().await);
        assert_eq!(
            case.h.gateway.count("download_media"),
            0,
            "the current size is what counts"
        );
        assert!(files_in(&month_dir(&case.folder)).is_empty());
    });
}

#[test]
fn an_interrupted_download_leaves_no_visible_file() {
    run(async {
        let mut case = case(&with_media("photo", Some(900), "pic.jpg"));
        for _ in 0..3 {
            case.h.gateway.script_download(
                CHAT,
                ID,
                DownloadScript {
                    chunks: vec![vec![1; 300]; 3],
                    fail_after: Some(2),
                    honours_limit: true,
                },
            );
            assert!(case.downloader.download_next().await);
            assert!(files_in(&month_dir(&case.folder)).is_empty());
            assert!(staging(&case.folder).is_empty());
        }
        assert!(
            !case.downloader.download_next().await,
            "three attempts, then it leaves the file alone"
        );
        assert!(saved_records(&case.folder).is_empty());
    });
}

#[test]
fn an_executable_is_renamed_and_marked_before_publication() {
    run(async {
        let mut case = case(&with_media("document", Some(100), "setup.exe"));
        case.h.gateway.script_download(
            CHAT,
            ID,
            DownloadScript {
                chunks: vec![vec![7; 100]],
                honours_limit: true,
                ..DownloadScript::default()
            },
        );
        assert!(case.downloader.download_next().await);
        assert_eq!(
            files_in(&month_dir(&case.folder))
                .iter()
                .filter(|name| !name.contains(':'))
                .cloned()
                .collect::<Vec<_>>(),
            ["5.exe.bin"]
        );
        assert_eq!(saved_records(&case.folder), ["media/2026-12/5.exe.bin"]);
        #[cfg(windows)]
        {
            let mut stream = month_dir(&case.folder).join("5.exe.bin").into_os_string();
            stream.push(":Zone.Identifier");
            let mark = std::fs::read_to_string(PathBuf::from(stream)).expect("the download mark");
            assert!(mark.contains("ZoneId=3"));
        }
    });
}

#[test]
fn stale_staging_files_are_removed_at_start() {
    let h_dir = tempfile::tempdir().expect("a folder");
    let folder = h_dir.path().join("alpha_-1001234567890");
    let staging = folder.join("media").join(STAGING_DIR);
    std::fs::create_dir_all(&staging).expect("created");
    homedeck_chats::state::save_state(
        &folder,
        &homedeck_chats::ChatState::new(CHAT, "Alpha", None, UtcSeconds(0)),
    )
    .expect("a state");
    let now = UtcSeconds::parse("2026-12-09T12:00:00Z").expect("a date");
    for (name, age) in [("old.part", 2 * 86_400), ("new.part", 100)] {
        let file = std::fs::File::create(staging.join(name)).expect("a file");
        let modified = std::time::UNIX_EPOCH
            + std::time::Duration::from_secs(u64::try_from(now.0 - age).expect("positive"));
        file.set_modified(modified).expect("the time is set");
    }
    assert_eq!(clean_staging(h_dir.path(), now), 1);
    assert_eq!(files_in(&staging), ["new.part"]);
}

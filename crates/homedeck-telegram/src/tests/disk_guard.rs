use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

use homedeck_chats::layout::list_parts;
use homedeck_chats::lock::ArchiveLock;
use homedeck_chats::reader::iter_part_records;

use super::fakes::*;
use crate::disk_guard::{DiskGuard, DiskUsage};
use crate::registry::Registry;
use crate::settings::GIB;
use crate::worker::ChatWorker;

/// Free space as if every byte on disk were `scale` bytes, so a few small parts stand for a
/// full volume; `observed` remembers what the media gate said at each question.
struct ScaledDisk {
    capacity: u64,
    scale: u64,
    media_paused: Rc<Cell<bool>>,
    observed: Rc<RefCell<Vec<bool>>>,
}

fn size_of(path: &Path) -> u64 {
    std::fs::read_dir(path)
        .map(|entries| {
            entries
                .flatten()
                .map(|entry| match entry.metadata() {
                    Ok(meta) if meta.is_dir() => size_of(&entry.path()),
                    Ok(meta) => meta.len(),
                    Err(_) => 0,
                })
                .sum()
        })
        .unwrap_or(0)
}

impl DiskUsage for ScaledDisk {
    fn free_bytes(&self, path: &Path) -> u64 {
        self.observed.borrow_mut().push(self.media_paused.get());
        self.capacity.saturating_sub(self.scale * size_of(path))
    }
}

struct Setup {
    h: Harness,
    registry: Rc<Registry<ScriptedGateway>>,
    workers: Vec<Rc<ChatWorker<ScriptedGateway>>>,
    guard: DiskGuard<ScriptedGateway, ScaledDisk>,
    media_paused: Rc<Cell<bool>>,
    observed: Rc<RefCell<Vec<bool>>>,
    folders: Vec<PathBuf>,
    _lock: Arc<ArchiveLock>,
}

/// Two chats with one part per month from `months`; the disk starts at `free_gib`.
fn setup(months: &[(&str, i64)], free_gib: f64, backfill_done: bool) -> Setup {
    let h = harness(|_, _| {});
    let registry = Rc::new(Registry::default());
    let mut workers = Vec::new();
    let mut folders = Vec::new();
    for (index, chat) in [CHAT, CHAT - 1].into_iter().enumerate() {
        let mut all = Vec::new();
        for (month, first) in months {
            all.extend(run_of(
                chat,
                *first + i64::try_from(index).expect("small") * 10_000,
                40,
                at(month),
            ));
        }
        let title = format!("Chat {index}");
        folders.push(seed(&h, chat, &title, &all, "live", backfill_done));
        let worker = h.worker(chat, &title);
        registry.add(Rc::clone(&worker));
        workers.push(worker);
    }
    let parts = folders
        .iter()
        .map(|folder| list_parts(folder).expect("parts").len() as u64)
        .sum::<u64>();
    let bytes = size_of(h.dir.path());
    let scale = GIB * parts / bytes;
    let capacity = (free_gib * GIB as f64) as u64 + scale * bytes;
    let lock = Arc::new(ArchiveLock::acquire(h.dir.path()).expect("the lock"));
    let media_paused = Rc::new(Cell::new(false));
    let observed = Rc::new(RefCell::new(Vec::new()));
    let disk = ScaledDisk {
        capacity,
        scale,
        media_paused: Rc::clone(&media_paused),
        observed: Rc::clone(&observed),
    };
    let guard = DiskGuard::new(
        Rc::clone(&h.env),
        Rc::clone(&registry),
        Arc::clone(&lock),
        disk,
        Rc::clone(&media_paused),
        Rc::default(),
    );
    Setup {
        h,
        registry,
        workers,
        guard,
        media_paused,
        observed,
        folders,
        _lock: lock,
    }
}

fn parts_left(folders: &[PathBuf]) -> usize {
    folders
        .iter()
        .map(|folder| list_parts(folder).expect("parts").len())
        .sum()
}

const OLD: [(&str, i64); 4] = [
    ("2026-02-10T12:00:00Z", 1),
    ("2026-03-10T12:00:00Z", 100),
    ("2026-04-10T12:00:00Z", 200),
    ("2026-05-10T12:00:00Z", 300),
];

#[test]
fn below_the_low_watermark_backfills_stop_for_good_with_floor_reason_disk() {
    run(async {
        let s = setup(&OLD, 20.0, false);
        let disk_low = s.guard.check_once().await.expect("a check");
        assert!(!disk_low, "plenty of room: nothing happens");
        assert!(!state_of(&s.folders[0]).expect("a state").backfill.done);

        let s = setup(&OLD, 14.0, false);
        let before = state_of(&s.folders[0]).expect("a state");
        assert!(s.guard.check_once().await.expect("a check"));
        for folder in &s.folders {
            let state = state_of(folder).expect("a state");
            assert!(state.backfill.done);
            assert_eq!(state.floor_reason.as_deref(), Some("disk"));
            assert!(state.floor_id >= before.backfill.oldest_done_id);
        }
        // A restarted worker does not start filling the disk again.
        s.h.gateway
            .set_messages(CHAT, run_of(CHAT, 1, 400, at("2026-01-10T12:00:00Z")));
        let worker = s.h.worker(CHAT, "Chat 0");
        spawn_worker(&worker);
        nap(120).await;
        assert!(s.h.gateway.calls_of("history_before").is_empty());
        let _ = s.workers;
    });
}

#[test]
fn oldest_parts_are_deleted_until_the_high_watermark() {
    run(async {
        let s = setup(&OLD, 13.5, true);
        let total = parts_left(&s.folders);
        assert_eq!(total, 8);
        assert!(s.guard.check_once().await.expect("a check"));

        assert_eq!(
            parts_left(&s.folders),
            total - 4,
            "stopped as soon as 17 GiB were free"
        );
        let mut dates = Vec::new();
        for folder in &s.folders {
            for part in list_parts(folder).expect("parts") {
                dates.push(
                    part.file_name()
                        .expect("a name")
                        .to_string_lossy()
                        .into_owned(),
                );
            }
        }
        dates.sort();
        assert!(
            dates
                .iter()
                .all(|name| name.starts_with("2026-04") || name.starts_with("2026-05")),
            "the oldest went first: {dates:?}"
        );
        assert!(
            s.h.notifications()
                .iter()
                .any(|(title, _)| *title == "disk_freed")
        );
    });
}

#[test]
fn the_last_thirty_days_are_never_deleted() {
    run(async {
        let recent = [("2026-11-20T12:00:00Z", 1), ("2026-12-01T12:00:00Z", 100)];
        let s = setup(&recent, 5.0, true);
        let total = parts_left(&s.folders);
        assert!(s.guard.check_once().await.expect("a check"));
        assert_eq!(parts_left(&s.folders), total);
        assert!(
            s.h.notifications()
                .iter()
                .any(|(title, _)| *title == "disk_exhausted")
        );
        for folder in &s.folders {
            assert!(iter_part_records(&list_parts(folder).expect("parts")[0]).is_ok());
        }
    });
}

#[test]
fn media_downloads_pause_before_history_is_deleted() {
    run(async {
        let s = setup(&OLD, 13.5, true);
        assert!(s.guard.check_once().await.expect("a check"));
        let observed = s.observed.borrow();
        assert!(!observed[0], "the first question came before the pause");
        assert!(
            observed[1..].iter().all(|paused| *paused),
            "every deletion followed the pause: {observed:?}"
        );
        assert!(s.media_paused.get());
        let _ = &s.registry;
    });
}

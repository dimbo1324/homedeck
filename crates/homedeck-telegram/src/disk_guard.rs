//! The disk guard and the media gate. Below the low watermark every unfinished history
//! download stops for good (the floor moves up to where it got, reason `disk`, so a restart
//! does not refill the disk); then the oldest parts go, newest 30 days excepted, until the
//! high watermark is reached. Media downloads pause first, before any history is deleted.

use std::cell::{Cell, RefCell};
use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use homedeck_chats::lock::ArchiveLock;
use homedeck_chats::state::ChatState;
use homedeck_chats::trim::{FLOOR_REASON_DISK, Trimmer};

use crate::clock::SECONDS_PER_MINUTE;
use crate::env::Env;
use crate::events::Level;
use crate::gateway::TelegramGateway;
use crate::halt::HaltResult;
use crate::io::run_blocking;
use crate::registry::Registry;
use crate::settings::GIB;
use crate::status::DiskView;
use crate::worker::ChatWorker;

pub(crate) trait DiskUsage {
    /// Free bytes on the volume holding `path`.
    fn free_bytes(&self, path: &Path) -> u64;
}

/// The real thing, over `homedeck-system`'s volume list. A volume it cannot place the path
/// on counts as unlimited: unknown space must never start deleting history.
pub(crate) struct SystemDisk;

impl DiskUsage for SystemDisk {
    fn free_bytes(&self, path: &Path) -> u64 {
        let Ok(volumes) = homedeck_system::list_volumes() else {
            return u64::MAX;
        };
        let target = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
        volumes
            .iter()
            .filter(|volume| target.starts_with(Path::new(&volume.mount_point)))
            .max_by_key(|volume| volume.mount_point.len())
            .map_or(u64::MAX, |volume| volume.available_bytes)
    }
}

fn stopped(state: &ChatState) -> ChatState {
    let first_listed = state
        .chunks
        .values()
        .map(|info| info.first_id)
        .filter(|id| *id != 0)
        .min()
        .unwrap_or(0);
    let reached = if state.backfill.oldest_done_id != 0 {
        state.backfill.oldest_done_id
    } else {
        first_listed
    };
    let mut next = state.clone();
    next.floor_id = state.floor_id.max(reached);
    next.floor_reason = Some(FLOOR_REASON_DISK.to_string());
    next.backfill.done = true;
    next
}

pub(crate) struct DiskGuard<G, D> {
    env: Rc<Env<G>>,
    registry: Rc<Registry<G>>,
    archive: Arc<ArchiveLock>,
    disk: D,
    media_paused: Rc<Cell<bool>>,
    view: Rc<RefCell<Option<DiskView>>>,
}

impl<G: TelegramGateway + 'static, D: DiskUsage> DiskGuard<G, D> {
    pub(crate) fn new(
        env: Rc<Env<G>>,
        registry: Rc<Registry<G>>,
        archive: Arc<ArchiveLock>,
        disk: D,
        media_paused: Rc<Cell<bool>>,
        view: Rc<RefCell<Option<DiskView>>>,
    ) -> Self {
        Self {
            env,
            registry,
            archive,
            disk,
            media_paused,
            view,
        }
    }

    fn low(&self) -> u64 {
        self.env.settings.disk.low_watermark_gb.saturating_mul(GIB)
    }

    fn high(&self) -> u64 {
        self.env.settings.disk.high_watermark_gb.saturating_mul(GIB)
    }

    pub(crate) async fn run(&self) {
        loop {
            if self.check_once().await.is_err() {
                self.env
                    .notifier
                    .log(Level::Error, "disk", None, "the disk guard's check failed");
            }
            tokio::time::sleep(Duration::from_secs(
                self.env
                    .settings
                    .disk
                    .check_every_minutes
                    .saturating_mul(SECONDS_PER_MINUTE),
            ))
            .await;
        }
    }

    /// True when free space was below the low watermark and trimming was attempted.
    pub(crate) async fn check_once(&self) -> HaltResult<bool> {
        let start_free = self.disk.free_bytes(&self.env.root);
        *self.view.borrow_mut() = Some(DiskView {
            free_bytes: start_free,
            low_bytes: self.low(),
            high_bytes: self.high(),
        });
        if start_free < self.low() {
            self.media_paused.set(true);
        } else if start_free >= self.high() {
            self.media_paused.set(false);
        }
        if start_free >= self.low() {
            return Ok(false);
        }
        let mut stopped_chats = 0;
        for worker in self.registry.all() {
            worker.pause_backfill();
            if self.stop_backfill(&worker).await {
                stopped_chats += 1;
            }
        }
        if stopped_chats > 0 {
            self.env.notifier.notify(
                Level::Warning,
                None,
                "disk_backfill_stopped",
                format!("history download stopped in {stopped_chats} chat(s) for lack of space; dig deeper continues it"),
            );
        }
        let (mut deleted, mut free, mut exhausted) = (0u32, start_free, false);
        while free < self.high() {
            if !self.delete_oldest_part().await? {
                exhausted = true;
                break;
            }
            deleted += 1;
            free = self.disk.free_bytes(&self.env.root);
        }
        if exhausted {
            self.env.notifier.notify(
                Level::Warning,
                None,
                "disk_exhausted",
                "space is low, everything allowed is already deleted",
            );
        }
        if deleted > 0 {
            let freed = free.saturating_sub(start_free) / GIB;
            self.env.notifier.notify(
                Level::Info,
                None,
                "disk_freed",
                format!("freed {freed} GB: deleted {deleted} parts"),
            );
        }
        Ok(true)
    }

    async fn stop_backfill(&self, worker: &ChatWorker<G>) -> bool {
        let _guard = worker.lock.lock().await;
        let Ok(Some(state)) = worker.store.load() else {
            return false;
        };
        if state.backfill.done {
            return false;
        }
        let next = stopped(&state);
        match worker.store.save(&next) {
            Ok(saved) => {
                worker.adopt(saved);
                true
            }
            Err(_) => false,
        }
    }

    /// Deletes the oldest part of any chat, with every chat's lock held so no worker writes
    /// meanwhile. False when nothing may be deleted.
    async fn delete_oldest_part(&self) -> HaltResult<bool> {
        let workers = self.registry.all();
        let mut guards = Vec::with_capacity(workers.len());
        for worker in &workers {
            guards.push(worker.lock.lock().await);
        }
        let (archive, clock, days) = (
            Arc::clone(&self.archive),
            self.env.clock.clone(),
            self.env.settings.disk.protect_recent_days,
        );
        let part = run_blocking(self.env.io, move || {
            Trimmer::new(&archive, clock).delete_oldest_part(days)
        })
        .await??;
        drop(guards);
        Ok(part.is_some())
    }
}

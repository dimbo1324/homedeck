//! Everything that runs once the account is signed in: the workers of the library's chats,
//! the event pump and router, the recheck scheduler, the disk guard and the media downloader,
//! each under the supervisor.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use homedeck_chats::layout::chat_folder_name;
use homedeck_chats::library::{ChatEntry, LibraryChange, LibraryWatcher};
use homedeck_chats::lock::ArchiveLock;
use homedeck_chats::refs::{display_ref, identity_of};
use homedeck_chats::textnorm::slugify;
use homedeck_chats::writer::Clock;
use tokio::task::AbortHandle;

use crate::clock::SECONDS_PER_DAY;
use crate::disk_guard::{DiskGuard, DiskUsage};
use crate::env::Env;
use crate::error::GatewayError;
use crate::events::Level;
use crate::flood::retry_on_flood;
use crate::gateway::{ChatEvent, TelegramGateway};
use crate::halt::Halt;
use crate::media::{MediaDownloader, clean_staging};
use crate::recheck::{STARTUP_STALE_AFTER, seconds_until_next, zone_of};
use crate::registry::Registry;
use crate::resolution::{ResolveStatus, ResolvedChat, Resolver};
use crate::router::Router;
use crate::settings::pause_of;
use crate::status::{
    ChatStatus, DiskView, LOOKUP_FAILED, LibraryResolution, RunState, ServiceStatus,
};
use crate::supervisor::Supervisor;
use crate::worker::{ChatWorker, STOP_GRACE, TrackedChat};

pub(super) struct Collector<G> {
    pub(super) env: Rc<Env<G>>,
    pub(super) registry: Rc<Registry<G>>,
    pub(super) archive: Arc<ArchiveLock>,
    supervisor: Supervisor,
    library: Option<LibraryWatcher>,
    resolver: Resolver,
    active: HashMap<String, i64>,
    unresolved: BTreeMap<String, String>,
    resolutions: BTreeMap<String, LibraryResolution>,
    runs: HashMap<i64, AbortHandle>,
    disk_view: Rc<RefCell<Option<DiskView>>>,
    cloud_warning: bool,
    synced_once: bool,
}

fn tracked(entry: &ChatEntry, resolved: &ResolvedChat) -> Option<TrackedChat> {
    let chat_id = resolved.chat_id?;
    let title = resolved
        .title
        .clone()
        .or_else(|| entry.name.clone())
        .unwrap_or_else(|| chat_id.to_string());
    let folder_name = chat_folder_name(&slugify(entry.name.as_deref().unwrap_or(&title)), chat_id);
    Some(TrackedChat {
        chat_id,
        title,
        username: resolved.username.clone(),
        folder_name,
    })
}

impl<G: TelegramGateway + 'static> Collector<G> {
    pub(super) async fn start<D: DiskUsage + 'static>(
        env: Rc<Env<G>>,
        archive: Arc<ArchiveLock>,
        library_path: PathBuf,
        disk: D,
    ) -> Self {
        let registry = Rc::new(Registry::default());
        let supervisor = Supervisor::new(env.notifier.clone());
        let media_paused = Rc::new(Cell::new(false));
        let disk_view = Rc::new(RefCell::new(None));
        clean_staging(&env.root, env.clock.now());

        let library = match LibraryWatcher::open(&library_path) {
            Ok(watcher) => Some(watcher),
            Err(_) => {
                env.notifier.log(
                    Level::Error,
                    "library",
                    None,
                    "the library could not be read",
                );
                None
            }
        };
        let cloud_warning = homedeck_chats::root::is_cloud_synced(
            &env.root,
            &homedeck_chats::root::cloud_dirs_from_env(),
        );

        let router = Rc::new(Router::new(
            Rc::clone(&registry),
            env.root.clone(),
            env.clock.clone(),
            env.io,
            env.notifier.clone(),
        ));
        let collector = Self {
            env: Rc::clone(&env),
            registry: Rc::clone(&registry),
            archive: Arc::clone(&archive),
            supervisor,
            library,
            resolver: Resolver::default(),
            active: HashMap::new(),
            unresolved: BTreeMap::new(),
            resolutions: BTreeMap::new(),
            runs: HashMap::new(),
            disk_view: Rc::clone(&disk_view),
            cloud_warning,
            synced_once: false,
        };
        collector.spawn_pump(router);
        collector.spawn_scheduler();
        collector.spawn_disk_guard(disk, Rc::clone(&media_paused));
        collector.spawn_media(media_paused);
        collector
    }

    fn spawn_pump(&self, router: Rc<Router<G>>) {
        let gateway = Rc::clone(&self.env.gateway);
        self.supervisor.spawn(
            "events".to_string(),
            move |attempt| {
                let (gateway, router) = (Rc::clone(&gateway), Rc::clone(&router));
                async move {
                    if attempt > 0 {
                        gateway.reconnect().await?;
                        router.handle(ChatEvent::Gap).await;
                    }
                    loop {
                        let event = gateway.next_event().await?;
                        router.handle(event).await;
                    }
                }
            },
            true,
        );
    }

    fn spawn_scheduler(&self) {
        let (env, registry) = (Rc::clone(&self.env), Rc::clone(&self.registry));
        self.supervisor.spawn(
            "recheck".to_string(),
            move |_| {
                let (env, registry) = (Rc::clone(&env), Rc::clone(&registry));
                async move { run_scheduler(&env, &registry).await }
            },
            true,
        );
    }

    fn spawn_disk_guard<D: DiskUsage + 'static>(&self, disk: D, media_paused: Rc<Cell<bool>>) {
        let guard = Rc::new(DiskGuard::new(
            Rc::clone(&self.env),
            Rc::clone(&self.registry),
            Arc::clone(&self.archive),
            disk,
            media_paused,
            Rc::clone(&self.disk_view),
        ));
        self.supervisor.spawn(
            "disk".to_string(),
            move |_| {
                let guard = Rc::clone(&guard);
                async move {
                    guard.run().await;
                    Ok(())
                }
            },
            true,
        );
    }

    fn spawn_media(&self, paused: Rc<Cell<bool>>) {
        let (env, registry) = (Rc::clone(&self.env), Rc::clone(&self.registry));
        self.supervisor.spawn(
            "media".to_string(),
            move |_| {
                let mut downloader =
                    MediaDownloader::new(Rc::clone(&env), Rc::clone(&registry), Rc::clone(&paused));
                async move {
                    downloader.run().await;
                    Ok(())
                }
            },
            true,
        );
    }

    /// Resolves the library's enabled entries and starts a worker for each chat found.
    async fn sync_library(&mut self) {
        let entries: Vec<ChatEntry> = match &self.library {
            Some(watcher) => watcher.current().enabled_entries().cloned().collect(),
            None => Vec::new(),
        };
        self.resolve_and_start(entries).await;
    }

    async fn resolve_and_start(&mut self, entries: Vec<ChatEntry>) {
        self.resolver.begin_pass();
        for entry in entries {
            let key = identity_of(&entry.reference);
            let shown = display_ref(&entry.reference, true);
            let now = self.env.clock.now();
            let gateway = Rc::clone(&self.env.gateway);
            let notifier = self.env.notifier.clone();
            let resolver = &mut self.resolver;
            let root = self.env.root.clone();
            let answer = retry_on_flood(&notifier, None, async || {
                resolver.resolve(&*gateway, &entry, &root, now).await
            })
            .await;
            let resolved = match answer {
                Ok(resolved) => resolved,
                Err(GatewayError::SessionRevoked) => return,
                Err(_) => {
                    self.unresolved
                        .insert(key.clone(), format!("{shown}: lookup failed"));
                    self.resolutions.insert(
                        key,
                        LibraryResolution {
                            reference: shown,
                            status: LOOKUP_FAILED,
                            chat_id: None,
                        },
                    );
                    continue;
                }
            };
            self.resolutions.insert(
                key.clone(),
                LibraryResolution {
                    reference: shown.clone(),
                    status: resolved.status.as_str(),
                    chat_id: resolved.chat_id,
                },
            );
            if resolved.found() {
                self.unresolved.remove(&key);
                if let Some(chat) = tracked(&entry, &resolved) {
                    self.active.insert(key, chat.chat_id);
                    if self.registry.get(chat.chat_id).is_none() {
                        self.start_worker(chat);
                    }
                }
            } else {
                let detail = if resolved.detail.is_empty() {
                    String::new()
                } else {
                    format!(" ({})", resolved.detail)
                };
                self.unresolved.insert(
                    key,
                    format!("{shown}: {}{detail}", resolved.status.as_str()),
                );
                if resolved.status == ResolveStatus::Ambiguous {
                    self.env.notifier.log(
                        Level::Warning,
                        "library",
                        None,
                        "an entry matches several dialogs",
                    );
                }
            }
        }
    }

    fn start_worker(&mut self, chat: TrackedChat) {
        let chat_id = chat.chat_id;
        let worker = ChatWorker::new(Rc::clone(&self.env), chat);
        self.registry.add(Rc::clone(&worker));
        let handle = self.supervisor.spawn(
            format!("chat-{chat_id}"),
            move |_| {
                let worker = Rc::clone(&worker);
                async move { worker.run().await }
            },
            true,
        );
        self.runs.insert(chat_id, handle);
    }

    async fn stop_worker(&mut self, chat_id: i64) {
        let Some(worker) = self.registry.get(chat_id) else {
            return;
        };
        worker.signals.stop();
        let _ = tokio::time::timeout(STOP_GRACE, worker.wait_exited()).await;
        if let Some(handle) = self.runs.remove(&chat_id) {
            handle.abort();
        }
        worker.drain();
        let _ = worker.flush().await;
        self.registry.remove(chat_id);
    }

    /// A tick of the library timer: reload when the file changed, retry what was unresolved.
    /// The first tick resolves the whole library; later ones apply an edit of the file, or
    /// retry what could not be resolved. Resolving can sleep through a flood wait, so the
    /// caller races this against its commands.
    pub(super) async fn check_library(&mut self) {
        if !self.synced_once {
            self.sync_library().await;
            self.synced_once = true;
            return;
        }
        let change = self.library.as_mut().and_then(LibraryWatcher::check);
        if let Some(change) = change {
            self.apply_change(change).await;
        } else if !self.unresolved.is_empty() {
            self.sync_library().await;
        }
    }

    pub(super) async fn apply_change(&mut self, change: LibraryChange) {
        for entry in change.removed.iter().chain(&change.disabled) {
            let key = identity_of(&entry.reference);
            self.unresolved.remove(&key);
            self.resolutions.remove(&key);
            self.resolver.forget(entry);
            if let Some(chat_id) = self.active.remove(&key)
                && !self.active.values().any(|other| *other == chat_id)
            {
                self.stop_worker(chat_id).await;
            }
        }
        let started: Vec<ChatEntry> = change
            .added
            .iter()
            .chain(&change.enabled)
            .cloned()
            .collect();
        self.resolve_and_start(started).await;
    }

    pub(super) fn status(&self, state: RunState) -> ServiceStatus {
        let workers = self.registry.all();
        let chats: Vec<ChatStatus> = workers.iter().map(|worker| worker.status()).collect();
        let now = self.env.clock.now().0;
        let flood_waits = workers
            .iter()
            .filter_map(|worker| {
                let until = worker.flood_until.get()?;
                Some((
                    worker.chat_id(),
                    u32::try_from((until.0 - now).max(0)).unwrap_or(0),
                ))
            })
            .collect();
        let mut warnings: Vec<String> = self.unresolved.values().cloned().collect();
        warnings.extend(
            self.supervisor
                .errors()
                .into_iter()
                .map(|(task, code)| format!("{task}: {code}")),
        );
        if let Some(error) = self
            .library
            .as_ref()
            .and_then(|watcher| watcher.last_error())
        {
            warnings.push(format!("library: {error}"));
        }
        if self.env.account_limited.get() {
            warnings.push("peer_flood".to_string());
        }
        if self.cloud_warning {
            warnings.push("archive_in_cloud_folder".to_string());
        }
        let paused = !chats.is_empty() && chats.iter().all(|chat| chat.paused);
        ServiceStatus {
            state: if state == RunState::Running && paused {
                RunState::Paused
            } else {
                state
            },
            chats,
            disk: self.disk_view.borrow().clone(),
            flood_waits,
            warnings,
            library: self.resolutions.values().cloned().collect(),
            library_synced: self.synced_once,
        }
    }

    pub(super) fn session_revoked(&self) -> bool {
        self.supervisor.session_revoked()
    }

    /// Stops every worker, each flushing its buffer, within `grace` altogether.
    pub(super) async fn shutdown(&mut self, grace: Duration) {
        let workers = self.registry.all();
        for worker in &workers {
            worker.signals.stop();
        }
        let waits = workers.iter().map(|worker| worker.wait_exited());
        let all = async {
            for wait in waits {
                wait.await;
            }
        };
        let _ = tokio::time::timeout(grace, all).await;
        self.supervisor.stop_all();
        for worker in &workers {
            worker.drain();
            if worker.flush().await.is_err() {
                self.env.notifier.log(
                    Level::Error,
                    "service",
                    Some(worker.chat_id()),
                    "the final flush failed",
                );
            }
        }
        let _ = self.env.gateway.save_update_state().await;
    }
}

/// Asks chats to recheck at start (when stale) and daily, one chat at a time with pauses.
pub(crate) async fn run_scheduler<G: TelegramGateway + 'static>(
    env: &Env<G>,
    registry: &Registry<G>,
) -> Result<(), Halt> {
    let recheck = &env.settings.recheck;
    if !recheck.enabled {
        return Ok(());
    }
    let days = recheck.days;
    let Some(zone) = zone_of(&recheck.timezone) else {
        return Ok(());
    };
    let now = env.clock.now();
    let stale: Vec<_> = registry
        .all()
        .into_iter()
        .filter(|worker| {
            worker.store.load().ok().flatten().is_none_or(|state| {
                state
                    .last_recheck_at
                    .is_none_or(|last| now.0 - last.0 > STARTUP_STALE_AFTER)
            })
        })
        .collect();
    request_pass(env, stale, days).await;
    loop {
        let wait = seconds_until_next(&recheck.daily_at, env.clock.now(), &zone)
            .unwrap_or(SECONDS_PER_DAY);
        tokio::time::sleep(Duration::from_secs(u64::try_from(wait).unwrap_or(1))).await;
        request_pass(env, registry.all(), days).await;
    }
}

pub(crate) async fn request_pass<G: TelegramGateway + 'static>(
    env: &Env<G>,
    workers: Vec<Rc<ChatWorker<G>>>,
    days: u32,
) {
    let pause = pause_of(env.settings.recheck.pause_between_chats_sec);
    for (index, worker) in workers.into_iter().enumerate() {
        if index > 0 {
            tokio::time::sleep(pause).await;
        }
        worker.request_recheck(Some(days));
    }
}

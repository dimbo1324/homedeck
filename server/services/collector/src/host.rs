//! The facade's lifecycle. `TelegramService::start` refuses to start without credentials,
//! with a damaged settings file, or while another process holds the archive; a daemon must
//! outlive all of those, so the host reports the reason through the status, keeps answering
//! commands with it, and tries again every [`RETRY`].

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, PoisonError, RwLock};
use std::time::{Duration, Instant};

use homedeck_telegram::{
    ForeignWriterProbe, SecretString as TelegramSecret, ServiceConfig, ServiceEvent, TelegramError,
    TelegramService,
};
use server_common::ctl::CollectorReply;
use server_common::env::{DataPaths, ServiceEnv, secret_names};
use server_common::secret::read_optional_secret;
use server_common::shutdown::GRACE;
use server_common::storage::{FIRST_PART, Kind, Storage, StorageError, parts_root_from_env};
use tokio::sync::mpsc::UnboundedSender;
use tokio::sync::{Mutex, Notify};
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;

use crate::convert::{error_reply, status_from};
use crate::pump;
use crate::settings;
use crate::status::{StatusCache, blank, run_state};
use crate::switch;

const RETRY: Duration = Duration::from_secs(30);
const DRAIN_COMMANDS: Duration = Duration::from_secs(5);
const SESSION_FILE: &str = "session.sqlite";

/// There is no ChatImport inside the container, so there is no second writer to look for.
struct NoForeignWriter;

impl ForeignWriterProbe for NoForeignWriter {
    fn chatimport_running(&self) -> bool {
        false
    }
}

/// Why the facade is not running, as the status and the command replies tell it.
#[derive(Debug, Clone)]
pub(crate) struct Failure {
    pub(crate) code: String,
    pub(crate) message: String,
    state: &'static str,
}

impl Failure {
    fn not_configured(message: &str) -> Self {
        Self {
            code: "not_configured".to_string(),
            message: message.to_string(),
            state: run_state::NOT_CONFIGURED,
        }
    }

    fn error(code: &str, message: impl Into<String>) -> Self {
        Self {
            code: code.to_string(),
            message: message.into(),
            state: run_state::ERROR,
        }
    }

    fn from_start(error: &TelegramError) -> Self {
        match error {
            TelegramError::NotConfigured => {
                Self::not_configured("api_id is not set in telegram.json or the tg_api_id secret")
            }
            other => Self::error(other.code(), other.to_string()),
        }
    }
}

/// Where the data folders and the parts after the first are, as this container sees them.
#[derive(Debug, Clone)]
pub(crate) struct Site {
    pub(crate) paths: DataPaths,
    pub(crate) parts_root: PathBuf,
}

impl Site {
    pub(crate) fn storage(&self) -> Result<Storage, StorageError> {
        Storage::load_with(&self.paths, self.parts_root.clone())
    }
}

pub(crate) struct Host {
    env: ServiceEnv,
    parts_root: PathBuf,
    cache: Arc<StatusCache>,
    events: UnboundedSender<ServiceEvent>,
    service: RwLock<Option<Arc<TelegramService>>>,
    failure: RwLock<Option<Failure>>,
    lifecycle: Mutex<()>,
    maintenance: AtomicBool,
    restart: Notify,
}

/// Why [`Host::while_stopped`] did not run its work.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum StopRefused {
    /// A command still held the facade after the grace for commands, so it was not stopped.
    Busy,
    /// The blocking task running the work did not finish.
    Task,
}

impl Host {
    pub(crate) fn new(
        env: ServiceEnv,
        cache: Arc<StatusCache>,
        events: UnboundedSender<ServiceEvent>,
    ) -> Self {
        Self {
            env,
            parts_root: parts_root_from_env(),
            cache,
            events,
            service: RwLock::new(None),
            failure: RwLock::new(None),
            lifecycle: Mutex::new(()),
            maintenance: AtomicBool::new(false),
            restart: Notify::new(),
        }
    }

    pub(crate) fn site(&self) -> Site {
        Site {
            paths: self.env.paths.clone(),
            parts_root: self.parts_root.clone(),
        }
    }

    #[cfg(test)]
    pub(crate) fn with_parts_root(mut self, parts_root: PathBuf) -> Self {
        self.parts_root = parts_root;
        self
    }

    pub(crate) fn current(&self) -> Option<Arc<TelegramService>> {
        self.service
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// The reply to a command while the facade is not running.
    pub(crate) fn not_running(&self) -> CollectorReply {
        let failure = self
            .failure
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        match failure {
            Some(failure) => error_reply(&failure.code, failure.message),
            None => error_reply("not_running", "the collector is starting"),
        }
    }

    fn record(&self, failure: Failure) {
        tracing::warn!(reason = %failure.code, retry_in_s = RETRY.as_secs(), "the collector cannot start");
        self.cache
            .set(blank(failure.state, vec![failure.message.clone()]));
        *self.failure.write().unwrap_or_else(PoisonError::into_inner) = Some(failure);
    }

    fn build_config(&self) -> Result<ServiceConfig, Failure> {
        let secrets_unreadable = |error: server_common::CommonError| {
            tracing::error!(%error, "a Telegram secret could not be read");
            Failure::error("secret_unreadable", "a Telegram secret could not be read")
        };
        let api_id = read_optional_secret(secret_names::TG_API_ID)
            .map_err(secrets_unreadable)?
            .filter(|secret| !secret.is_empty())
            .map(|secret| secret.expose().trim().parse::<i64>())
            .transpose()
            .map_err(|_| Failure::error("bad_api_id", "the tg_api_id secret is not a number"))?;
        let api_hash = read_optional_secret(secret_names::TG_API_HASH)
            .map_err(secrets_unreadable)?
            .filter(|secret| !secret.is_empty());
        let settings = settings::load(&self.env.paths.telegram_json(), api_id)
            .map_err(|error| Failure::error("invalid_settings", error.to_string()))?;
        if settings.telegram.api_id <= 0 || api_hash.is_none() {
            return Err(Failure::not_configured(
                "api_id and api_hash are not configured (secrets tg_api_id and tg_api_hash)",
            ));
        }
        let archive_root = active_archive(&self.site())?;
        prepare_dir(&self.env.paths.session)?;
        let paths = &self.env.paths;
        Ok(ServiceConfig {
            archive_root,
            library_path: paths.chats_toml(),
            session_path: paths.session.join(SESSION_FILE),
            settings,
            api_hash: api_hash.map(|secret| TelegramSecret::new(secret.expose())),
            probe: Arc::new(NoForeignWriter),
        })
    }

    async fn start_once(&self, cancel: &CancellationToken) -> Result<JoinHandle<()>, Failure> {
        let _lifecycle = self.lifecycle.lock().await;
        let config = self.build_config()?;
        let (sender, receiver) = crossbeam_channel::unbounded();
        let service = tokio::task::spawn_blocking(move || TelegramService::start(config, sender))
            .await
            .map_err(|_| Failure::error("thread", "the collector's start task failed"))?
            .map_err(|error| Failure::from_start(&error))?;
        self.cache.set(status_from(&service.status()));
        *self.service.write().unwrap_or_else(PoisonError::into_inner) = Some(Arc::new(service));
        *self.failure.write().unwrap_or_else(PoisonError::into_inner) = None;
        tracing::info!("the collector started");
        Ok(pump::spawn(receiver, self.events.clone(), cancel.clone()))
    }

    fn take_service(&self) -> Option<Arc<TelegramService>> {
        self.service
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
    }

    /// Stops the facade within [`GRACE`]: the live buffers are flushed and the archive lock
    /// released. Commands still running get a few seconds to finish first, because `stop`
    /// needs the only reference.
    async fn stop(&self) -> bool {
        let Some(service) = self.take_service() else {
            return true;
        };
        let stopped = tokio::task::spawn_blocking(move || {
            let limit = Instant::now() + DRAIN_COMMANDS;
            while Arc::strong_count(&service) > 1 && Instant::now() < limit {
                std::thread::sleep(Duration::from_millis(100));
            }
            match Arc::try_unwrap(service) {
                Ok(service) => {
                    service.stop(GRACE);
                    true
                }
                Err(shared) => {
                    drop(shared);
                    false
                }
            }
        })
        .await;
        match stopped {
            Ok(clean) => clean,
            Err(_) => {
                tracing::error!("the collector's stop task failed");
                false
            }
        }
    }

    /// Runs `work` while the facade is stopped and the archive lock released, then lets the
    /// run loop start it again at once. A start that was under way finishes first; none
    /// begins while `work` runs.
    pub(crate) async fn while_stopped<T, F>(&self, work: F) -> Result<T, StopRefused>
    where
        T: Send + 'static,
        F: FnOnce() -> T + Send + 'static,
    {
        let _lifecycle = self.lifecycle.lock().await;
        self.maintenance.store(true, Ordering::SeqCst);
        let outcome = if self.stop().await {
            tokio::task::spawn_blocking(work)
                .await
                .map_err(|_| StopRefused::Task)
        } else {
            Err(StopRefused::Busy)
        };
        self.maintenance.store(false, Ordering::SeqCst);
        self.restart.notify_one();
        outcome
    }

    async fn discard(&self) {
        let Some(service) = self.take_service() else {
            return;
        };
        let _ = tokio::task::spawn_blocking(move || drop(service)).await;
    }

    /// Starts the facade, restarts it when it ends by itself, and stops it on `cancel`.
    pub(crate) async fn run(self: Arc<Self>, cancel: CancellationToken) {
        while !cancel.is_cancelled() {
            match self.start_once(&cancel).await {
                Ok(mut pump) => {
                    tokio::select! {
                        () = cancel.cancelled() => {
                            self.stop().await;
                            let _ = pump.await;
                            return;
                        }
                        _ = &mut pump => {
                            self.discard().await;
                            if self.maintenance.load(Ordering::SeqCst) {
                                tracing::info!("the collector was stopped for maintenance");
                                self.record(Failure::error("maintenance", "the collector is stopped for a moment"));
                            } else {
                                tracing::error!("the collector's event channel closed; restarting it");
                                self.record(Failure::error("service_ended", "the collector ended unexpectedly"));
                            }
                        }
                    }
                }
                Err(failure) => self.record(failure),
            }
            tokio::select! {
                () = cancel.cancelled() => break,
                () = tokio::time::sleep(RETRY) => {}
                () = self.restart.notified() => {}
            }
        }
    }
}

/// The folder the archive is written to, from the registry at every start. A registry that
/// cannot be read, a part that is not attached or belongs to another installation, and a part
/// file that cannot be put right are failures the status shows: the collector never falls back
/// to part 1, which would write the archive into the wrong disk.
fn active_archive(site: &Site) -> Result<PathBuf, Failure> {
    let storage = site.storage().map_err(|error| {
        tracing::error!(%error, "the storage registry cannot be read");
        Failure::error(
            "storage_registry",
            "the storage registry cannot be read; the collector waits",
        )
    })?;
    let number = storage.active(Kind::Archive);
    let root = storage.active_dir(Kind::Archive);
    if number == FIRST_PART {
        prepare_dir(&root)?;
    } else if !storage.is_online(number) {
        tracing::warn!(
            part = number,
            "the part the archive is written to is not attached"
        );
        return Err(Failure::error(
            "part_offline",
            format!("part {number}, where the archive is written, is not attached"),
        ));
    }
    storage.verify_part(number).map_err(|error| {
        tracing::error!(part = number, %error, "the active part cannot be verified");
        Failure::error(
            "part_unverified",
            format!("part {number}, where the archive is written, cannot be verified"),
        )
    })?;
    switch::ensure_active_meta(&storage).map_err(|error| {
        tracing::error!(part = number, %error, "the active part's file cannot be written");
        Failure::error(
            "part_file",
            format!("the file of part {number} cannot be written"),
        )
    })?;
    Ok(root)
}

fn prepare_dir(path: &Path) -> Result<(), Failure> {
    std::fs::create_dir_all(path).map_err(|error| {
        tracing::error!(%error, path = %path.display(), "could not create a folder");
        Failure::error("io", "a data folder could not be created")
    })
}

#[cfg(test)]
mod tests;

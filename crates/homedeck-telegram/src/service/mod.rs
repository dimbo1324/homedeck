//! The blocking facade. One OS thread runs a `current_thread` tokio runtime; the front end
//! talks to it through channels and never sees a future or a grammers type.

pub(crate) mod collector;
mod commands;
mod runtime;

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use crossbeam_channel::{Sender, bounded};
use homedeck_chats::integrity::CheckIssue;
use homedeck_chats::lock::ArchiveLock;
use homedeck_core::AppPaths;
use tokio::sync::mpsc;

use crate::clock::SharedClock;
use crate::env::Limits;
use crate::error::{Result, TelegramError};
use crate::events::{Notifier, ServiceEvent};
use crate::gateway::grammers::GrammersGateway;
use crate::gateway::{DialogInfo, TelegramGateway};
use crate::io::IoMode;
use crate::login::LoginReply;
use crate::secret::SecretString;
use crate::settings::TelegramSettings;
use crate::status::{RunState, ServiceStatus};

const COMMAND_TIMEOUT: Duration = Duration::from_secs(30);

/// How long the collector's thread may take to report that it is up.
const START_TIMEOUT: Duration = Duration::from_secs(30);

pub enum ServiceCommand {
    Pause {
        chat: Option<i64>,
    },
    Resume {
        chat: Option<i64>,
    },
    Recheck {
        chat: Option<i64>,
        days: Option<u32>,
    },
    Refetch {
        chat: i64,
    },
    BackfillDeeper {
        chat: Option<i64>,
    },
    Trim {
        percent: u8,
        chat: Option<i64>,
    },
    Check {
        repair: bool,
    },
    ReloadLibrary,
    LoginStart {
        phone: String,
    },
    LoginCode {
        code: String,
    },
    LoginPassword {
        password: SecretString,
    },
    Logout,
    ListDialogs,
}

impl std::fmt::Debug for ServiceCommand {
    /// Names the command only: a phone number or a code must not reach a log through `{:?}`.
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let name = match self {
            Self::Pause { .. } => "Pause",
            Self::Resume { .. } => "Resume",
            Self::Recheck { .. } => "Recheck",
            Self::Refetch { .. } => "Refetch",
            Self::BackfillDeeper { .. } => "BackfillDeeper",
            Self::Trim { .. } => "Trim",
            Self::Check { .. } => "Check",
            Self::ReloadLibrary => "ReloadLibrary",
            Self::LoginStart { .. } => "LoginStart",
            Self::LoginCode { .. } => "LoginCode",
            Self::LoginPassword { .. } => "LoginPassword",
            Self::Logout => "Logout",
            Self::ListDialogs => "ListDialogs",
        };
        formatter.write_str(name)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrimSummary {
    pub parts_deleted: usize,
    pub records_trimmed: u64,
    pub freed_bytes: u64,
}

#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum CommandReply {
    Done,
    /// How many chats the command reached.
    Chats(usize),
    Trimmed(TrimSummary),
    Checked(Vec<CheckIssue>),
    Login(LoginReply),
    Dialogs(Vec<DialogInfo>),
}

/// Whether a ChatImport (the Python archiver, a second writer) is running.
pub trait ForeignWriterProbe: Send + Sync {
    fn chatimport_running(&self) -> bool;
}

/// Looks for a `chatimport` process by name, through the system module. It does not read
/// anything of ChatImport's own folders.
#[derive(Debug, Default)]
pub struct ProcessProbe;

pub(crate) fn is_chatimport_name(name: &str) -> bool {
    let lowered = name.to_lowercase();
    let stem = lowered.strip_suffix(".exe").unwrap_or(&lowered);
    stem == "chatimport"
}

impl ForeignWriterProbe for ProcessProbe {
    fn chatimport_running(&self) -> bool {
        homedeck_system::list_processes().is_ok_and(|processes| {
            processes
                .iter()
                .any(|process| is_chatimport_name(&process.name))
        })
    }
}

pub struct ServiceConfig {
    pub archive_root: PathBuf,
    pub library_path: PathBuf,
    pub session_path: PathBuf,
    pub settings: TelegramSettings,
    pub api_hash: Option<SecretString>,
    pub probe: Arc<dyn ForeignWriterProbe>,
}

impl ServiceConfig {
    /// The library and the session where [`crate::paths`] puts them.
    pub fn for_paths(
        paths: &AppPaths,
        settings: TelegramSettings,
        archive_root: PathBuf,
        api_hash: Option<SecretString>,
    ) -> Self {
        Self {
            archive_root,
            library_path: crate::paths::library_path(paths),
            session_path: crate::paths::session_path(paths),
            settings,
            api_hash,
            probe: Arc::new(ProcessProbe),
        }
    }
}

pub(crate) enum Envelope {
    Command(ServiceCommand, Sender<Result<CommandReply>>),
    Stop(Duration),
}

pub struct TelegramService {
    commands: mpsc::UnboundedSender<Envelope>,
    status: Arc<Mutex<ServiceStatus>>,
    thread: Option<JoinHandle<()>>,
}

pub(crate) struct Wiring {
    pub limits: Limits,
    pub io: IoMode,
    pub clock: SharedClock,
}

impl Default for Wiring {
    fn default() -> Self {
        Self {
            limits: Limits::default(),
            io: IoMode::Pool,
            clock: SharedClock::system(),
        }
    }
}

impl TelegramService {
    /// Takes the archive lock, then starts the collector's thread. Fails when collection is
    /// off in the settings, `api_id` is missing, ChatImport is running, or another process
    /// holds the archive.
    pub fn start(config: ServiceConfig, events: Sender<ServiceEvent>) -> Result<Self> {
        if config.settings.telegram.api_id <= 0 {
            return Err(TelegramError::NotConfigured);
        }
        let (session_path, archive_root) =
            (config.session_path.clone(), config.archive_root.clone());
        let (api_id, api_hash) = (
            i32::try_from(config.settings.telegram.api_id)
                .map_err(|_| TelegramError::NotConfigured)?,
            config.api_hash.clone(),
        );
        let threshold = config.settings.telegram.flood_sleep_threshold;
        let include_names = config.settings.output.include_sender_names;
        Self::start_with(config, events, Wiring::default(), move |clock| {
            GrammersGateway::new(
                &session_path,
                &archive_root,
                api_id,
                api_hash,
                threshold,
                include_names,
                clock,
            )
        })
    }

    pub(crate) fn start_with<G, F>(
        config: ServiceConfig,
        events: Sender<ServiceEvent>,
        wiring: Wiring,
        make_gateway: F,
    ) -> Result<Self>
    where
        G: TelegramGateway + 'static,
        F: FnOnce(SharedClock) -> Result<G> + Send + 'static,
    {
        config.settings.validate()?;
        if !config.settings.collector.enabled {
            return Err(TelegramError::Disabled);
        }
        if config.probe.chatimport_running() {
            return Err(TelegramError::ChatImportRunning);
        }
        let archive = Arc::new(ArchiveLock::acquire(&config.archive_root)?);
        let status = Arc::new(Mutex::new(ServiceStatus::empty(RunState::Starting)));
        let (commands, receiver) = mpsc::unbounded_channel();
        let (started, ready) = bounded::<Result<()>>(1);
        let shared = Arc::clone(&status);
        let thread = std::thread::Builder::new()
            .name("telegram".to_string())
            .spawn(move || {
                runtime::run_thread(
                    config,
                    wiring,
                    archive,
                    make_gateway,
                    events,
                    shared,
                    receiver,
                    started,
                );
            })
            .map_err(|_| TelegramError::Thread)?;
        match ready.recv_timeout(START_TIMEOUT) {
            Ok(Ok(())) => Ok(Self {
                commands,
                status,
                thread: Some(thread),
            }),
            Ok(Err(error)) => {
                let _ = thread.join();
                Err(error)
            }
            Err(_) => Err(TelegramError::Thread),
        }
    }

    /// Blocks until the service answers, up to [`COMMAND_TIMEOUT`].
    pub fn command(&self, command: ServiceCommand) -> Result<CommandReply> {
        let (reply, answer) = bounded(1);
        self.commands
            .send(Envelope::Command(command, reply))
            .map_err(|_| TelegramError::NotRunning)?;
        answer
            .recv_timeout(COMMAND_TIMEOUT)
            .map_err(|_| TelegramError::Timeout)?
    }

    /// The latest snapshot; never waits.
    pub fn status(&self) -> ServiceStatus {
        self.status
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    /// Flushes the live buffers within `grace` and releases the archive lock.
    pub fn stop(mut self, grace: Duration) {
        self.shutdown(grace);
    }

    fn shutdown(&mut self, grace: Duration) {
        if let Some(thread) = self.thread.take() {
            let _ = self.commands.send(Envelope::Stop(grace));
            let _ = thread.join();
        }
    }
}

impl Drop for TelegramService {
    fn drop(&mut self) {
        self.shutdown(crate::worker::STOP_GRACE);
    }
}

pub(crate) fn notifier_for(events: Sender<ServiceEvent>) -> Notifier {
    Notifier::new(events)
}

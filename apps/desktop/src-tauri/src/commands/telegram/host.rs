//! The one running collector, and the thread that turns its events into Tauri events.
//!
//! The engine ([`homedeck_telegram`]) is a blocking facade: one OS thread runs the runtime,
//! and the front end talks to it through [`ServiceCommand`]. This module owns that one
//! facade, its last snapshot, and the forwarding thread, so every window sees one account
//! and one session — never two collectors under one authorization key, which would break
//! MTProto's own message numbering.
//!
//! Nothing here reaches Telegram on its own: [`TelegramService::start`] does, after the
//! settings, the archive lock and the process probe all agree. Tests drive the same state
//! machine through the scripted gateway in the engine crate.

use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crossbeam_channel::unbounded;
use homedeck_telegram::{
    CommandReply, Level, LoginStep, RunState, ServiceCommand, ServiceConfig, ServiceEvent,
    ServiceStatus, TelegramService,
};
use tauri::{AppHandle, Emitter, Runtime};

use crate::dto::{TelegramCollectorStatus, TelegramLogEvent, TelegramLoginEvent};
use crate::error::{CommandError, code};

/// The event carrying a fresh snapshot of the collector.
pub const STATUS_EVENT: &str = "telegram:status";
/// The event carrying a sign-in step.
pub const LOGIN_EVENT: &str = "telegram:login";
/// The event carrying a short line for the activity log.
pub const LOG_EVENT: &str = "telegram:log";

/// How long a stop waits for the workers to flush and release the archive.
pub const STOP_LIMIT: Duration = Duration::from_secs(5);

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

#[derive(Default)]
struct Inner {
    /// Shared so that a command can run without holding [`TelegramHost::inner`]: a sign-in
    /// step waits on the network for up to the engine's 30 s, and `is_running`, `status` and
    /// a stop at exit must not queue behind it.
    service: Option<Arc<TelegramService>>,
    forwarder: Option<JoinHandle<()>>,
}

pub struct TelegramHost {
    inner: Mutex<Inner>,
    status: Arc<Mutex<ServiceStatus>>,
}

impl Default for TelegramHost {
    fn default() -> Self {
        Self {
            inner: Mutex::new(Inner::default()),
            status: Arc::new(Mutex::new(ServiceStatus::empty(RunState::Stopped))),
        }
    }
}

fn step_name(step: LoginStep) -> &'static str {
    match step {
        LoginStep::NeedPhone => "need_phone",
        LoginStep::NeedCode => "need_code",
        LoginStep::NeedPassword => "need_password",
        LoginStep::Authorized => "authorized",
    }
}

fn level_name(level: Level) -> &'static str {
    match level {
        Level::Info => "info",
        Level::Warning => "warning",
        Level::Error => "error",
    }
}

impl TelegramHost {
    /// Starts the collector. Fails when one is already running, collection is off, the
    /// account is not configured, ChatImport is running, or the archive is locked.
    pub fn start<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        config: ServiceConfig,
    ) -> Result<(), CommandError> {
        let mut inner = lock(&self.inner);
        if inner.service.is_some() {
            return Err(CommandError::coded(
                code::COLLECTOR_RUNNING,
                "the collector is already running",
            ));
        }
        let (sender, receiver) = unbounded();
        let service = TelegramService::start(config, sender).map_err(CommandError::from)?;
        *lock(&self.status) = service.status();

        let app = app.clone();
        let status = Arc::clone(&self.status);
        let forwarder = match std::thread::Builder::new()
            .name("telegram-events".to_string())
            .spawn(move || {
                while let Ok(event) = receiver.recv() {
                    forward(&app, &status, event);
                }
            }) {
            Ok(handle) => handle,
            Err(_) => {
                service.stop(STOP_LIMIT);
                return Err(CommandError::coded(
                    code::COLLECTOR_NOT_RUNNING,
                    "the collector's event thread could not start",
                ));
            }
        };
        inner.service = Some(Arc::new(service));
        inner.forwarder = Some(forwarder);
        Ok(())
    }

    /// Sends one command to the running service. Blocks up to the engine's own timeout, but
    /// never while holding the host's lock.
    pub fn command(&self, command: ServiceCommand) -> Result<CommandReply, CommandError> {
        let service = lock(&self.inner).service.clone().ok_or_else(|| {
            CommandError::coded(code::COLLECTOR_NOT_RUNNING, "the collector is not running")
        })?;
        service.command(command).map_err(CommandError::from)
    }

    /// Waits until the engine has left `Starting` (connected and asked Telegram whether the
    /// session is signed in), or `limit` passed. Returns the state it reached.
    pub fn wait_ready(&self, limit: Duration) -> RunState {
        let started = Instant::now();
        loop {
            let service = lock(&self.inner).service.clone();
            let Some(service) = service else {
                return RunState::Stopped;
            };
            let state = service.status().state;
            if state != RunState::Starting || started.elapsed() >= limit {
                return state;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    /// What a stopped host reports until the next start, so the module can tell "signed
    /// out" apart from "collection off".
    pub fn set_idle(&self, state: RunState) {
        if !self.is_running() {
            *lock(&self.status) = ServiceStatus::empty(state);
        }
    }

    /// The latest snapshot; never waits for the service.
    pub fn status(&self) -> TelegramCollectorStatus {
        let status = lock(&self.status).clone();
        TelegramCollectorStatus::from_service(&status)
    }

    pub fn is_running(&self) -> bool {
        lock(&self.inner).service.is_some()
    }

    /// Stops the service and waits for its thread, within `grace`.
    pub fn stop(&self, grace: Duration) {
        let (service, forwarder) = {
            let mut inner = lock(&self.inner);
            (inner.service.take(), inner.forwarder.take())
        };
        // A command still in flight holds the other reference; when it returns, dropping it
        // stops the engine, and the forwarder's join below waits for that either way.
        if let Some(service) = service.and_then(|service| Arc::try_unwrap(service).ok()) {
            service.stop(grace);
        }
        if let Some(forwarder) = forwarder {
            let _ = forwarder.join();
        }
        *lock(&self.status) = ServiceStatus::empty(RunState::Stopped);
    }
}

fn forward<R: Runtime>(app: &AppHandle<R>, status: &Mutex<ServiceStatus>, event: ServiceEvent) {
    match event {
        ServiceEvent::Status(next) => {
            let snapshot = TelegramCollectorStatus::from_service(&next);
            *lock(status) = *next;
            let _ = app.emit(STATUS_EVENT, snapshot);
        }
        ServiceEvent::Login { step, problem } => {
            let _ = app.emit(
                LOGIN_EVENT,
                TelegramLoginEvent {
                    step: step_name(step).to_string(),
                    problem: problem.map(str::to_string),
                    wait_seconds: None,
                },
            );
        }
        ServiceEvent::Log {
            level,
            component,
            chat_id,
            message,
        } => {
            let _ = app.emit(
                LOG_EVENT,
                TelegramLogEvent {
                    level: level_name(level).to_string(),
                    component: component.to_string(),
                    chat_id,
                    message,
                },
            );
        }
        ServiceEvent::Notification {
            level,
            chat_id,
            title,
            message,
        } => {
            let _ = app.emit(
                LOG_EVENT,
                TelegramLogEvent {
                    level: level_name(level).to_string(),
                    component: title.to_string(),
                    chat_id,
                    message,
                },
            );
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_host_that_never_started_reports_stopped_and_refuses_commands() {
        let host = TelegramHost::default();
        assert!(!host.is_running());
        assert_eq!(host.status().state, "stopped");
        assert!(matches!(
            host.command(ServiceCommand::ReloadLibrary),
            Err(error) if error.code == Some(code::COLLECTOR_NOT_RUNNING)
        ));
    }

    #[test]
    fn stopping_an_idle_host_is_harmless_and_leaves_it_stopped() {
        let host = TelegramHost::default();
        host.stop(Duration::from_millis(10));
        assert!(!host.is_running());
        assert_eq!(host.status().state, "stopped");
    }

    #[test]
    fn every_login_step_has_a_stable_word() {
        assert_eq!(step_name(LoginStep::NeedPhone), "need_phone");
        assert_eq!(step_name(LoginStep::NeedCode), "need_code");
        assert_eq!(step_name(LoginStep::NeedPassword), "need_password");
        assert_eq!(step_name(LoginStep::Authorized), "authorized");
    }
}

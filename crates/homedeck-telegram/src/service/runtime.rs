//! The collector thread: connect, sign in if needed, collect, answer commands, stop.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crossbeam_channel::Sender;
use homedeck_chats::lock::ArchiveLock;
use tokio::sync::mpsc;

use super::collector::Collector;
use super::{Envelope, ServiceConfig, Wiring, notifier_for};
use crate::clock::SharedClock;
use crate::disk_guard::SystemDisk;
use crate::env::Env;
use crate::error::{GatewayError, Result, TelegramError};
use crate::events::{LoginStep, Notifier, ServiceEvent};
use crate::gateway::TelegramGateway;
use crate::login::LoginFlow;
use crate::slots::BackfillSlots;
use crate::status::{RunState, ServiceStatus};
use crate::worker::STOP_GRACE;

const RETRY_CONNECT: Duration = Duration::from_secs(30);
const STATUS_EVERY: Duration = Duration::from_millis(500);

pub(super) struct Service<G> {
    pub(super) gateway: Rc<G>,
    pub(super) env: Rc<Env<G>>,
    pub(super) archive: Arc<ArchiveLock>,
    pub(super) library_path: std::path::PathBuf,
    pub(super) notifier: Notifier,
    pub(super) login: LoginFlow,
    pub(super) collector: Option<Collector<G>>,
    pub(super) state: RunState,
    status: Arc<Mutex<ServiceStatus>>,
}

#[allow(clippy::too_many_arguments)]
pub(super) fn run_thread<G, F>(
    config: ServiceConfig,
    wiring: Wiring,
    archive: Arc<ArchiveLock>,
    make_gateway: F,
    events: Sender<ServiceEvent>,
    status: Arc<Mutex<ServiceStatus>>,
    mut commands: mpsc::UnboundedReceiver<Envelope>,
    started: Sender<Result<()>>,
) where
    G: TelegramGateway + 'static,
    F: FnOnce(SharedClock) -> Result<G>,
{
    let Ok(runtime) = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    else {
        let _ = started.send(Err(TelegramError::Thread));
        return;
    };
    let local = tokio::task::LocalSet::new();
    local.block_on(&runtime, async move {
        let gateway = match make_gateway(wiring.clock.clone()) {
            Ok(gateway) => Rc::new(gateway),
            Err(error) => {
                let _ = started.send(Err(error));
                return;
            }
        };
        let _ = started.send(Ok(()));
        let notifier = notifier_for(events);
        let settings = Rc::new(config.settings);
        let env = Rc::new(Env {
            gateway: Rc::clone(&gateway),
            slots: BackfillSlots::new(settings.backfill.max_parallel_chats),
            settings,
            clock: wiring.clock,
            root: config.archive_root,
            notifier: notifier.clone(),
            io: wiring.io,
            limits: wiring.limits,
            account_limited: Rc::new(Cell::new(false)),
        });
        let mut service = Service {
            gateway,
            env,
            archive,
            library_path: config.library_path,
            notifier,
            login: LoginFlow::new(false),
            collector: None,
            state: RunState::Starting,
            status,
        };
        let grace = service.serve(&mut commands).await;
        service.shutdown(grace).await;
    });
}

impl<G: TelegramGateway + 'static> Service<G> {
    pub(super) fn publish(&self) {
        let snapshot = match &self.collector {
            Some(collector) => collector.status(self.state),
            None => ServiceStatus::empty(self.state),
        };
        *self
            .status
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = snapshot.clone();
        self.notifier.send(ServiceEvent::Status(Box::new(snapshot)));
    }

    fn set_state(&mut self, state: RunState) {
        self.state = state;
        self.publish();
    }

    /// Waits for a stop; every other command is refused while the account is not usable.
    async fn wait_or_stop(
        &self,
        commands: &mut mpsc::UnboundedReceiver<Envelope>,
        wait: Duration,
    ) -> Option<Duration> {
        let sleep = tokio::time::sleep(wait);
        tokio::pin!(sleep);
        loop {
            tokio::select! {
                () = &mut sleep => return None,
                envelope = commands.recv() => match envelope {
                    None => return Some(STOP_GRACE),
                    Some(Envelope::Stop(grace)) => return Some(grace),
                    Some(Envelope::Command(_, reply)) => {
                        let _ = reply.send(Err(TelegramError::Gateway(GatewayError::Network)));
                    }
                },
            }
        }
    }

    async fn bring_up(
        &mut self,
        commands: &mut mpsc::UnboundedReceiver<Envelope>,
    ) -> Option<Duration> {
        loop {
            self.set_state(RunState::Starting);
            let ready = match self.gateway.connect().await {
                Ok(()) => self.gateway.is_authorized().await,
                Err(error) => Err(error),
            };
            match ready {
                Ok(true) => {
                    self.login = LoginFlow::new(true);
                    self.begin_collecting().await;
                    return None;
                }
                Ok(false) => {
                    self.login = LoginFlow::new(false);
                    self.notifier.send(ServiceEvent::Login {
                        step: LoginStep::NeedPhone,
                        problem: None,
                    });
                    self.set_state(RunState::NeedLogin);
                    return None;
                }
                Err(error) => {
                    self.notifier.log(
                        crate::events::Level::Error,
                        "service",
                        None,
                        format!("cannot connect ({})", error.code()),
                    );
                    self.set_state(RunState::Error);
                    if let Some(grace) = self.wait_or_stop(commands, RETRY_CONNECT).await {
                        return Some(grace);
                    }
                }
            }
        }
    }

    pub(super) async fn begin_collecting(&mut self) {
        let collector = Collector::start(
            Rc::clone(&self.env),
            Arc::clone(&self.archive),
            self.library_path.clone(),
            SystemDisk,
        )
        .await;
        self.collector = Some(collector);
        self.set_state(RunState::Running);
    }

    /// Serves until a stop; returns the grace period the stop asked for.
    async fn serve(&mut self, commands: &mut mpsc::UnboundedReceiver<Envelope>) -> Duration {
        if let Some(grace) = self.bring_up(commands).await {
            return grace;
        }
        let mut status_tick = tokio::time::interval(STATUS_EVERY);
        status_tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        let mut library_tick = tokio::time::interval(Duration::from_secs(
            self.env.settings.library.reload_check_seconds,
        ));
        library_tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tokio::select! {
                envelope = commands.recv() => match envelope {
                    None => return STOP_GRACE,
                    Some(Envelope::Stop(grace)) => return grace,
                    Some(Envelope::Command(command, reply)) => {
                        let answer = self.handle(command).await;
                        let _ = reply.send(answer);
                        self.publish();
                    }
                },
                _ = status_tick.tick() => {
                    if self.collector.as_ref().is_some_and(Collector::session_revoked) {
                        self.session_lost().await;
                    }
                    self.publish();
                }
                _ = library_tick.tick() => {
                    if let Some(grace) = self.library_tick(commands).await {
                        return grace;
                    }
                }
            }
        }
    }

    /// Checks the library, but a stop or a command that arrives meanwhile does not wait for
    /// a flood wait in the middle of resolving a chat: the check is dropped and tried again at
    /// the next tick.
    async fn library_tick(
        &mut self,
        commands: &mut mpsc::UnboundedReceiver<Envelope>,
    ) -> Option<Duration> {
        let collector = self.collector.as_mut()?;
        let arrived = tokio::select! {
            () = collector.check_library() => return None,
            envelope = commands.recv() => envelope,
        };
        match arrived {
            None => Some(STOP_GRACE),
            Some(Envelope::Stop(grace)) => Some(grace),
            Some(Envelope::Command(command, reply)) => {
                let answer = self.handle(command).await;
                let _ = reply.send(answer);
                self.publish();
                None
            }
        }
    }

    /// The session was revoked from Telegram's side: everything stops and a sign-in is asked.
    async fn session_lost(&mut self) {
        if let Some(mut collector) = self.collector.take() {
            collector.shutdown(STOP_GRACE).await;
        }
        self.login.logged_out();
        self.notifier.send(ServiceEvent::Login {
            step: LoginStep::NeedPhone,
            problem: Some("session_revoked"),
        });
        self.set_state(RunState::NeedLogin);
    }

    pub(super) async fn shutdown(&mut self, grace: Duration) {
        self.state = RunState::Stopping;
        self.publish();
        if let Some(mut collector) = self.collector.take() {
            collector.shutdown(grace).await;
        }
        self.gateway.shutdown().await;
        self.state = RunState::Stopped;
        self.publish();
    }
}

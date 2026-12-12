//! What the front end can ask of a running service.

use std::rc::Rc;
use std::sync::Arc;

use homedeck_chats::integrity;
use homedeck_chats::state::ChatState;
use homedeck_chats::trim::Trimmer;
use homedeck_chats::writer::Clock;

use super::runtime::Service;
use super::{CommandReply, ServiceCommand, TrimSummary};
use crate::error::{Result, TelegramError};
use crate::events::{Level, LoginStep, ServiceEvent};
use crate::flood::retry_on_flood;
use crate::gateway::TelegramGateway;
use crate::io::run_blocking;
use crate::status::RunState;
use crate::worker::ChatWorker;

impl<G: TelegramGateway + 'static> Service<G> {
    fn targets(&self, chat: Option<i64>) -> Result<Vec<Rc<ChatWorker<G>>>> {
        let collector = self.collector.as_ref().ok_or(TelegramError::NotRunning)?;
        match chat {
            None => Ok(collector.registry.all()),
            Some(id) => collector
                .registry
                .get(id)
                .map(|worker| vec![worker])
                .ok_or(TelegramError::BadCommand("no such chat in the library")),
        }
    }

    pub(super) async fn handle(&mut self, command: ServiceCommand) -> Result<CommandReply> {
        match command {
            ServiceCommand::Pause { chat } => {
                let workers = self.targets(chat)?;
                workers.iter().for_each(|worker| worker.pause());
                Ok(CommandReply::Chats(workers.len()))
            }
            ServiceCommand::Resume { chat } => {
                let workers = self.targets(chat)?;
                self.env.account_limited.set(false);
                workers.iter().for_each(|worker| {
                    worker.resume();
                    worker.resume_backfill();
                });
                Ok(CommandReply::Chats(workers.len()))
            }
            ServiceCommand::Recheck { chat, days } => {
                let workers = self.targets(chat)?;
                crate::service::collector::request_pass(
                    &self.env,
                    workers.clone(),
                    days.unwrap_or(self.env.settings.recheck.days),
                )
                .await;
                Ok(CommandReply::Chats(workers.len()))
            }
            ServiceCommand::Refetch { chat } => {
                let workers = self.targets(Some(chat))?;
                workers.iter().for_each(|worker| worker.request_refetch());
                Ok(CommandReply::Chats(workers.len()))
            }
            ServiceCommand::BackfillDeeper { chat } => {
                let workers = self.targets(chat)?;
                for worker in &workers {
                    self.dig_deeper(worker).await?;
                }
                Ok(CommandReply::Chats(workers.len()))
            }
            ServiceCommand::Trim { percent, chat } => self.trim(percent, chat).await,
            ServiceCommand::Check { repair } => self.check(repair).await,
            ServiceCommand::ReloadLibrary => {
                let collector = self.collector.as_mut().ok_or(TelegramError::NotRunning)?;
                collector.check_library().await;
                Ok(CommandReply::Done)
            }
            ServiceCommand::LoginStart { phone } => {
                let reply = self.login.request_code(&*self.gateway, &phone).await;
                self.after_login_step(&reply);
                Ok(CommandReply::Login(reply))
            }
            ServiceCommand::LoginCode { code } => {
                let reply = self.login.submit_code(&*self.gateway, &code).await;
                self.after_login_step(&reply);
                self.collect_if_authorized(&reply).await;
                Ok(CommandReply::Login(reply))
            }
            ServiceCommand::LoginPassword { password } => {
                let reply = self.login.submit_password(&*self.gateway, password).await;
                self.after_login_step(&reply);
                self.collect_if_authorized(&reply).await;
                Ok(CommandReply::Login(reply))
            }
            ServiceCommand::Logout => {
                self.gateway.sign_out().await?;
                if let Some(mut collector) = self.collector.take() {
                    collector.shutdown(crate::worker::STOP_GRACE).await;
                }
                self.login.logged_out();
                self.notifier.send(ServiceEvent::Login {
                    step: LoginStep::NeedPhone,
                    problem: None,
                });
                self.state = RunState::NeedLogin;
                Ok(CommandReply::Done)
            }
            ServiceCommand::ListDialogs => {
                if self.state == RunState::NeedLogin {
                    return Err(TelegramError::NotRunning);
                }
                let gateway = Rc::clone(&self.gateway);
                let dialogs =
                    retry_on_flood(&self.notifier, None, async || gateway.list_dialogs().await)
                        .await?;
                Ok(CommandReply::Dialogs(dialogs))
            }
        }
    }

    fn after_login_step(&self, reply: &crate::login::LoginReply) {
        self.notifier.send(ServiceEvent::Login {
            step: reply.step,
            problem: reply.problem,
        });
    }

    async fn collect_if_authorized(&mut self, reply: &crate::login::LoginReply) {
        if reply.step == LoginStep::Authorized
            && reply.problem.is_none()
            && self.collector.is_none()
        {
            self.begin_collecting().await;
        }
    }

    /// Lowers the floor so the tail walks further back; what is on disk stays.
    async fn dig_deeper(&self, worker: &Rc<ChatWorker<G>>) -> Result<()> {
        let _guard = worker.lock.lock().await;
        let mut state: ChatState = worker.store.require()?;
        if state.backfill.oldest_done_id == 0 {
            state.backfill.oldest_done_id = state
                .chunks
                .values()
                .map(|chunk| chunk.first_id)
                .filter(|id| *id != 0)
                .min()
                .unwrap_or(0);
        }
        state.floor_id = 0;
        state.floor_reason = None;
        state.backfill.done = false;
        let saved = worker.store.save(&state)?;
        worker.adopt(saved);
        worker.resume_backfill();
        Ok(())
    }

    async fn trim(&self, percent: u8, chat: Option<i64>) -> Result<CommandReply> {
        let collector = self.collector.as_ref().ok_or(TelegramError::NotRunning)?;
        let workers = collector.registry.all();
        let mut guards = Vec::with_capacity(workers.len());
        for worker in &workers {
            guards.push(worker.lock.lock().await);
        }
        let (archive, clock) = (Arc::clone(&collector.archive), self.env.clock.clone());
        let report = run_blocking(self.env.io, move || {
            Trimmer::new(&archive, clock).trim_percent(percent, chat)
        })
        .await
        .map_err(|_| TelegramError::Thread)??;
        drop(guards);
        self.notifier.notify(
            Level::Info,
            chat,
            "trimmed",
            format!("trimmed {} records", report.trimmed_records),
        );
        Ok(CommandReply::Trimmed(TrimSummary {
            parts_deleted: report.deleted_parts.len(),
            records_trimmed: report.trimmed_records,
            freed_bytes: report.freed_bytes,
        }))
    }

    async fn check(&self, repair: bool) -> Result<CommandReply> {
        let root = self.env.root.clone();
        let archive = Arc::clone(&self.archive);
        let now = self.env.clock.now();
        let workers = match (&self.collector, repair) {
            (Some(collector), true) => collector.registry.all(),
            _ => Vec::new(),
        };
        let mut guards = Vec::with_capacity(workers.len());
        for worker in &workers {
            guards.push(worker.lock.lock().await);
        }
        let issues = run_blocking(self.env.io, move || {
            if repair {
                integrity::repair(&archive, now)
            } else {
                integrity::check(&root)
            }
        })
        .await
        .map_err(|_| TelegramError::Thread)??;
        drop(guards);
        Ok(CommandReply::Checked(issues))
    }
}

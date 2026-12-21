//! The command server (spec F-COL-2): requests on `ctl.collector.<command>`, one JSON reply.
//!
//! A phone number, a login code and a password live only in the request body and in the
//! `ServiceCommand` built from it: none is logged, none is echoed, and the request is never
//! formatted with `{:?}`.

use std::sync::Arc;

use futures::StreamExt;
use homedeck_telegram::{SecretString, ServiceCommand};
use serde_json::Value;
use server_common::bus::Bus;
use server_common::ctl::{CollectorReply, CollectorRequest, commands};
use server_common::error::CommonError;
use server_common::logging::{note, observe, trace_id};
use server_common::{process, subjects};
use tokio_util::sync::CancellationToken;

use crate::convert::{error_reply, reply_from, telegram_error};
use crate::host::{Host, StopRefused};
use crate::status::StatusCache;
use crate::switch::{self, Switched};
use crate::wipe::{self, WipeError, Wiped, WipedParts};

const MAX_ACTOR_CHARS: usize = 64;
const MAX_PHONE_CHARS: usize = 32;
const MAX_CODE_DIGITS: usize = 12;

struct Refused(CollectorReply);

impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match &self.0 {
            CollectorReply::Error { code, .. } => f.write_str(code),
            _ => f.write_str("refused"),
        }
    }
}

pub(crate) struct CommandServer {
    bus: Bus,
    dispatcher: Dispatcher,
}

/// The body of a request. A missing `actor` is tolerated (a caller asking for `status` may
/// send `{}` or nothing).
fn parse_request(payload: &[u8]) -> Result<CollectorRequest, CollectorReply> {
    if payload.iter().all(u8::is_ascii_whitespace) {
        return Ok(CollectorRequest::default());
    }
    let bad = || error_reply("bad_request", "the request body is not a valid command");
    let mut value: Value = serde_json::from_slice(payload).map_err(|_| bad())?;
    let object = value.as_object_mut().ok_or_else(bad)?;
    object
        .entry("actor")
        .or_insert_with(|| Value::String("unknown".to_string()));
    serde_json::from_value(value).map_err(|_| bad())
}

fn missing(what: &str) -> CollectorReply {
    error_reply("bad_request", format!("{what} is required"))
}

/// Every non-digit removed: Telegram voids a code that is sent back to it with separators
/// still in, and a caller may have forgotten to strip them.
fn digits_only(code: &str) -> String {
    code.chars().filter(char::is_ascii_digit).collect()
}

fn build(command: &str, request: CollectorRequest) -> Result<ServiceCommand, CollectorReply> {
    let chat = request.chat_id;
    match command {
        commands::PAUSE => Ok(ServiceCommand::Pause { chat }),
        commands::RESUME => Ok(ServiceCommand::Resume { chat }),
        commands::RECHECK => Ok(ServiceCommand::Recheck {
            chat,
            days: request.days,
        }),
        commands::REFETCH => Ok(ServiceCommand::Refetch {
            chat: chat.ok_or_else(|| missing("chat_id"))?,
        }),
        commands::BACKFILL_DEEPER => Ok(ServiceCommand::BackfillDeeper { chat }),
        commands::TRIM => {
            let percent = request.percent.ok_or_else(|| missing("percent"))?;
            if !(1..=100).contains(&percent) {
                return Err(error_reply(
                    "bad_request",
                    "percent must be between 1 and 100",
                ));
            }
            Ok(ServiceCommand::Trim { percent, chat })
        }
        commands::CHECK => Ok(ServiceCommand::Check {
            repair: request.repair,
        }),
        commands::RELOAD_LIBRARY => Ok(ServiceCommand::ReloadLibrary),
        commands::LOGIN_START => {
            let phone = request.phone.map(|phone| phone.trim().to_string());
            match phone {
                Some(phone) if !phone.is_empty() && phone.chars().count() <= MAX_PHONE_CHARS => {
                    Ok(ServiceCommand::LoginStart { phone })
                }
                _ => Err(missing("phone")),
            }
        }
        commands::LOGIN_CODE => {
            let code = digits_only(&request.code.ok_or_else(|| missing("code"))?);
            if code.is_empty() || code.len() > MAX_CODE_DIGITS {
                return Err(error_reply(
                    "bad_request",
                    "the code must be 1 to 12 digits",
                ));
            }
            Ok(ServiceCommand::LoginCode { code })
        }
        commands::LOGIN_PASSWORD => {
            let password = request.password.filter(|password| !password.is_empty());
            password
                .map(|password| ServiceCommand::LoginPassword {
                    password: SecretString::new(password),
                })
                .ok_or_else(|| missing("password"))
        }
        commands::LOGOUT => Ok(ServiceCommand::Logout),
        commands::LIST_DIALOGS => Ok(ServiceCommand::ListDialogs),
        _ => Err(error_reply("unknown_command", "no such collector command")),
    }
}

fn busy() -> CollectorReply {
    error_reply(
        "busy",
        "a command still runs; the collector was not stopped",
    )
}

fn refused_switch(error: &switch::SwitchError) -> CollectorReply {
    tracing::warn!(code = error.code(), "the storage switch was refused");
    error_reply(error.code(), error.to_string())
}

fn actor_of(request: &CollectorRequest) -> String {
    request
        .actor
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, ':' | '_' | '-'))
        .take(MAX_ACTOR_CHARS)
        .collect()
}

impl CommandServer {
    pub(crate) fn new(bus: Bus, host: Arc<Host>, cache: Arc<StatusCache>) -> Self {
        Self {
            bus,
            dispatcher: Dispatcher { host, cache },
        }
    }

    /// Answers requests until `cancel` fires. Each request runs in its own task, so a login
    /// waiting on Telegram never delays a `status`.
    pub(crate) async fn run(self: Arc<Self>, cancel: CancellationToken) -> Result<(), CommonError> {
        let mut requests = self
            .bus
            .client()
            .subscribe(subjects::ctl_collector("*"))
            .await
            .map_err(CommonError::bus)?;
        tracing::info!("command server listening");
        loop {
            let message = tokio::select! {
                () = cancel.cancelled() => return Ok(()),
                next = requests.next() => match next {
                    Some(message) => message,
                    None => return Err(CommonError::bus("the command subscription ended")),
                },
            };
            let server = Arc::clone(&self);
            tokio::spawn(async move {
                let trace = trace_id::accept(
                    message
                        .headers
                        .as_ref()
                        .and_then(|headers| headers.get(trace_id::EVENT_HEADER))
                        .map(|value| value.as_str()),
                );
                trace_id::scope(trace, server.answer(message)).await;
            });
        }
    }

    async fn answer(&self, message: async_nats::Message) {
        let Some(reply_to) = message.reply.clone() else {
            tracing::debug!("a command without a reply subject was ignored");
            return;
        };
        let command = message
            .subject
            .as_str()
            .rsplit('.')
            .next()
            .unwrap_or_default()
            .to_string();
        let reply = self.dispatcher.dispatch(&command, &message.payload).await;
        let bytes = match serde_json::to_vec(&reply) {
            Ok(bytes) => bytes,
            Err(error) => {
                tracing::error!(%error, command, "a reply could not be encoded");
                return;
            }
        };
        if let Err(error) = self.bus.client().publish(reply_to, bytes.into()).await {
            tracing::warn!(%error, command, "a reply could not be sent");
        }
    }
}

/// The command logic without the bus: parse, map, run on the facade, map the reply.
pub(crate) struct Dispatcher {
    host: Arc<Host>,
    cache: Arc<StatusCache>,
}

impl Dispatcher {
    pub(crate) async fn dispatch(&self, command: &str, payload: &[u8]) -> CollectorReply {
        let request = match parse_request(payload) {
            Ok(request) => request,
            Err(reply) => return reply,
        };
        if command == commands::STATUS {
            return CollectorReply::Status {
                status: Box::new(self.cache.snapshot()),
            };
        }
        let span = process!("collector.command", command, actor = %actor_of(&request));
        if command == commands::WIPE_ARCHIVE {
            return match observe(span, self.wipe()).await {
                Ok(reply) | Err(Refused(reply)) => reply,
            };
        }
        if command == commands::STORAGE_SWITCH {
            return match observe(span, self.storage_switch(request.number)).await {
                Ok(reply) | Err(Refused(reply)) => reply,
            };
        }
        match observe(span, self.execute(command, request)).await {
            Ok(reply) | Err(Refused(reply)) => reply,
        }
    }

    /// Stops the facade, removes the chat folders of every online part, starts it again. The
    /// control API mounts the archive read-only on purpose, so this is the only place a
    /// cleanup can delete it. A part that is not attached is named in the reply and left alone.
    async fn wipe(&self) -> Result<CollectorReply, Refused> {
        let site = self.host.site();
        let outcome = self
            .host
            .while_stopped(move || {
                let storage = site.storage().map_err(|error| {
                    tracing::error!(%error, "the storage registry cannot be read for a wipe");
                    WipeError::Registry
                })?;
                wipe::wipe_parts(&storage)
            })
            .await;
        match outcome {
            Ok(Ok(WipedParts {
                wiped:
                    Wiped {
                        chats,
                        files,
                        bytes,
                    },
                offline,
            })) => {
                note("chats", chats);
                note("files", files);
                note("bytes", bytes);
                note("offline_parts", offline.len());
                Ok(CollectorReply::Wiped {
                    chats,
                    files,
                    bytes,
                    offline_parts: offline,
                })
            }
            Ok(Err(error @ (WipeError::Listing | WipeError::Registry))) => {
                Err(Refused(error_reply("wipe_failed", error.to_string())))
            }
            Ok(Err(error @ WipeError::Removing { .. })) => {
                Err(Refused(error_reply("wipe_incomplete", error.to_string())))
            }
            Err(StopRefused::Busy) => Err(Refused(busy())),
            Err(StopRefused::Task) => Err(Refused(error_reply(
                "internal",
                "the wipe could not be run",
            ))),
        }
    }

    /// The archive continues in part `number` (docs/storage-parts.md, "The switch"). What can
    /// be refused without stopping the collector is refused first; the rest runs with the
    /// facade stopped, which starts again on whichever part the registry names afterwards.
    async fn storage_switch(&self, number: Option<u32>) -> Result<CollectorReply, Refused> {
        let number = number.ok_or_else(|| Refused(missing("number")))?;
        let site = self.host.site();
        let checked = {
            let site = site.clone();
            tokio::task::spawn_blocking(move || switch::preflight(&site, number)).await
        };
        match checked {
            Ok(Ok(())) => {}
            Ok(Err(error)) => return Err(Refused(refused_switch(&error))),
            Err(_) => {
                return Err(Refused(error_reply(
                    "internal",
                    "the switch could not be checked",
                )));
            }
        }
        let outcome = self
            .host
            .while_stopped(move || switch::run_from_disk(&site, number))
            .await;
        match outcome {
            Ok(Ok(Switched {
                number,
                chats,
                files,
                bytes,
                skipped_folders,
            })) => {
                note("part", number);
                note("chats", chats);
                note("files", files);
                note("bytes", bytes);
                note("skipped_folders", skipped_folders);
                Ok(CollectorReply::Switched {
                    number,
                    chats,
                    files,
                    bytes,
                    skipped_folders,
                })
            }
            Ok(Err(error)) => Err(Refused(refused_switch(&error))),
            Err(StopRefused::Busy) => Err(Refused(busy())),
            Err(StopRefused::Task) => Err(Refused(error_reply(
                "internal",
                "the switch could not be run",
            ))),
        }
    }

    async fn execute(
        &self,
        command: &str,
        request: CollectorRequest,
    ) -> Result<CollectorReply, Refused> {
        let service_command = build(command, request).map_err(Refused)?;
        let Some(service) = self.host.current() else {
            return Err(Refused(self.host.not_running()));
        };
        let outcome = tokio::task::spawn_blocking(move || service.command(service_command)).await;
        match outcome {
            Ok(Ok(reply)) => Ok(reply_from(&reply)),
            Ok(Err(error)) => Err(Refused(telegram_error(&error))),
            Err(error) => {
                tracing::error!(%error, "the command task failed");
                Err(Refused(error_reply(
                    "internal",
                    "the command could not be run",
                )))
            }
        }
    }
}

#[cfg(test)]
mod tests;

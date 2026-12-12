//! Library entries to chats. A reference never makes the account join anything: an invite to
//! a chat the account is not in gives `NeedToJoin`, and the person joins in Telegram's own
//! app. Answers that were found are kept, and the ones that may change are asked again at
//! most every ten minutes, because resolving a username is what earns long flood waits.

use std::collections::HashMap;
use std::path::Path;

use homedeck_chats::UtcSeconds;
use homedeck_chats::layout::iter_chat_folders;
use homedeck_chats::library::ChatEntry;
use homedeck_chats::refs::{CHANNEL_ID_BASE, ParsedRef, RefKind, identity_of, parse_ref};
use homedeck_chats::state::load_state;
use homedeck_chats::textnorm::casefold;
use unicode_normalization::UnicodeNormalization;

use crate::error::GatewayError;
use crate::gateway::{DialogInfo, InviteCheck, TelegramGateway};

pub(crate) const RETRY_UNRESOLVED_SECONDS: i64 = 600;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResolveStatus {
    Found,
    NeedToJoin,
    NotFound,
    Ambiguous,
    NotAChat,
}

impl ResolveStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Found => "found",
            Self::NeedToJoin => "need_to_join",
            Self::NotFound => "not_found",
            Self::Ambiguous => "ambiguous",
            Self::NotAChat => "not_a_chat",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedChat {
    pub status: ResolveStatus,
    pub chat_id: Option<i64>,
    pub title: Option<String>,
    pub username: Option<String>,
    pub detail: &'static str,
}

impl ResolvedChat {
    fn failed(status: ResolveStatus, detail: &'static str) -> Self {
        Self {
            status,
            chat_id: None,
            title: None,
            username: None,
            detail,
        }
    }

    fn from_dialog(dialog: &DialogInfo) -> Self {
        if !dialog.kind.is_chat() {
            return Self::failed(ResolveStatus::NotAChat, "not a group or channel");
        }
        Self {
            status: ResolveStatus::Found,
            chat_id: Some(dialog.chat_id),
            title: Some(dialog.title.clone()),
            username: dialog.username.clone(),
            detail: "",
        }
    }

    pub fn found(&self) -> bool {
        self.status == ResolveStatus::Found && self.chat_id.is_some()
    }
}

/// A public name already known from a chat's saved state: no request needed, and the
/// session still holds the access hash it learned then.
fn known_username(root: &Path, username: &str) -> Option<ResolvedChat> {
    let wanted = casefold(username);
    iter_chat_folders(root)
        .ok()?
        .into_iter()
        .find_map(|folder| {
            let state = load_state(&folder).ok().flatten()?;
            let name = state.username.as_deref()?;
            (casefold(name) == wanted).then(|| ResolvedChat {
                status: ResolveStatus::Found,
                chat_id: Some(state.chat_id),
                title: Some(state.title.clone()),
                username: state.username.clone(),
                detail: "",
            })
        })
}

#[derive(Default)]
pub(crate) struct Resolver {
    answers: HashMap<String, ResolvedChat>,
    retry_at: HashMap<String, UtcSeconds>,
    dialogs: Option<Vec<DialogInfo>>,
}

fn nfc(text: &str) -> String {
    text.nfc().collect()
}

impl Resolver {
    /// A new pass looks at the account's dialogs once, however many entries use them.
    pub(crate) fn begin_pass(&mut self) {
        self.dialogs = None;
    }

    pub(crate) fn forget(&mut self, entry: &ChatEntry) {
        let key = identity_of(&entry.reference);
        self.answers.remove(&key);
        self.retry_at.remove(&key);
    }

    pub(crate) async fn resolve<G: TelegramGateway>(
        &mut self,
        gateway: &G,
        entry: &ChatEntry,
        root: &Path,
        now: UtcSeconds,
    ) -> Result<ResolvedChat, GatewayError> {
        let key = identity_of(&entry.reference);
        if let Some(answer) = self.answers.get(&key) {
            let settled = answer.found()
                || !matches!(
                    answer.status,
                    ResolveStatus::NeedToJoin | ResolveStatus::NotFound
                );
            if settled || self.retry_at.get(&key).is_some_and(|at| now < *at) {
                return Ok(answer.clone());
            }
        }
        let parsed = parse_ref(&entry.reference);
        let answer = self.ask(gateway, &parsed, root).await?;
        if matches!(
            answer.status,
            ResolveStatus::NeedToJoin | ResolveStatus::NotFound
        ) {
            self.retry_at
                .insert(key.clone(), UtcSeconds(now.0 + RETRY_UNRESOLVED_SECONDS));
        } else {
            self.retry_at.remove(&key);
        }
        self.answers.insert(key, answer.clone());
        Ok(answer)
    }

    async fn dialogs<G: TelegramGateway>(
        &mut self,
        gateway: &G,
    ) -> Result<&[DialogInfo], GatewayError> {
        if self.dialogs.is_none() {
            self.dialogs = Some(gateway.list_dialogs().await?);
        }
        Ok(self.dialogs.as_deref().unwrap_or_default())
    }

    async fn ask<G: TelegramGateway>(
        &mut self,
        gateway: &G,
        parsed: &ParsedRef,
        root: &Path,
    ) -> Result<ResolvedChat, GatewayError> {
        match parsed.kind() {
            RefKind::Public => {
                if let Some(known) = known_username(root, parsed.value()) {
                    return Ok(known);
                }
                Ok(match gateway.resolve_username(parsed.value()).await? {
                    Some(dialog) => ResolvedChat::from_dialog(&dialog),
                    None => ResolvedChat::failed(ResolveStatus::NotFound, "no such username"),
                })
            }
            RefKind::Invite => Ok(match gateway.check_invite(parsed.value()).await? {
                InviteCheck::Invalid => {
                    ResolvedChat::failed(ResolveStatus::NotFound, "invite is invalid or expired")
                }
                InviteCheck::NotMember { title } => ResolvedChat {
                    title,
                    ..ResolvedChat::failed(
                        ResolveStatus::NeedToJoin,
                        "join the chat from your account, then reload the library",
                    )
                },
                InviteCheck::Member(dialog) => ResolvedChat::from_dialog(&dialog),
            }),
            RefKind::Numeric => {
                let number = parsed.number().unwrap_or(0);
                let mut wanted = vec![number];
                if number > 0 {
                    wanted.extend([-number, -(CHANNEL_ID_BASE + number)]);
                }
                let dialogs = self.dialogs(gateway).await?;
                let matches: Vec<&DialogInfo> = dialogs
                    .iter()
                    .filter(|dialog| wanted.contains(&dialog.chat_id))
                    .collect();
                let chosen = matches
                    .iter()
                    .find(|dialog| dialog.kind.is_chat())
                    .or(matches.first());
                Ok(chosen.map_or_else(
                    || ResolvedChat::failed(ResolveStatus::NotFound, "not among your dialogs"),
                    |dialog| ResolvedChat::from_dialog(dialog),
                ))
            }
            RefKind::Title => {
                let wanted = nfc(parsed.value());
                let dialogs = self.dialogs(gateway).await?;
                let matches: Vec<&DialogInfo> = dialogs
                    .iter()
                    .filter(|dialog| {
                        dialog.kind.is_chat() && !dialog.deactivated && nfc(&dialog.title) == wanted
                    })
                    .collect();
                Ok(match matches.as_slice() {
                    [] => {
                        ResolvedChat::failed(ResolveStatus::NotFound, "no dialog with this title")
                    }
                    [only] => ResolvedChat::from_dialog(only),
                    _ => ResolvedChat::failed(
                        ResolveStatus::Ambiguous,
                        "several dialogs share this title; use a link",
                    ),
                })
            }
        }
    }
}

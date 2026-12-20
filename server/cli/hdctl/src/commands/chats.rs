use reqwest::Method;
use serde_json::Value;
use server_common::api::{Accepted, AddChat, ChatView, UpdateChat};

use super::{Context, confirm};
use crate::args::ChatsCommand;
use crate::client::{SHORT, Target};
use crate::error::CliError;
use crate::output::{clip, opt, opt_time, table, yes_no};

pub(crate) async fn run(context: &Context, command: ChatsCommand) -> Result<(), CliError> {
    match command {
        ChatsCommand::List => list(context).await,
        ChatsCommand::Add {
            reference,
            name,
            tags,
            local_only,
        } => {
            let body = AddChat {
                reference,
                name,
                tags,
                local_only,
                lang_hint: None,
            };
            let value = context
                .client
                .post(&["v1", "chats"], Some(to_value(&body)?))
                .await?;
            context.show(value, |chat: ChatView| format!("added {}", describe(&chat)))
        }
        ChatsCommand::Remove { reference, yes } => {
            confirm(
                &format!("Remove {reference} from the library? Archived messages are kept."),
                yes,
            )?;
            let value = context
                .client
                .call(
                    Target::Api,
                    Method::DELETE,
                    &["v1", "chats", &reference],
                    &[("confirm", "true".to_string())],
                    None,
                    SHORT,
                )
                .await?;
            context.show(value, |done: Accepted| {
                done.detail.unwrap_or_else(|| "removed".to_string())
            })
        }
        ChatsCommand::Pause { reference } => toggle(context, reference, "pause").await,
        ChatsCommand::Resume { reference } => toggle(context, reference, "resume").await,
        ChatsCommand::Set {
            reference,
            assignments,
        } => set(context, &reference, &assignments).await,
    }
}

fn to_value<T: serde::Serialize>(body: &T) -> Result<Value, CliError> {
    serde_json::to_value(body).map_err(CliError::other)
}

fn describe(chat: &ChatView) -> String {
    format!(
        "{} (local_only: {})",
        chat.reference,
        yes_no(chat.local_only)
    )
}

async fn list(context: &Context) -> Result<(), CliError> {
    let value = context.client.get(&["v1", "chats"], &[]).await?;
    context.show(value, |chats: Vec<ChatView>| {
        if chats.is_empty() {
            return "No chats in the library.".to_string();
        }
        let rows: Vec<Vec<String>> = chats
            .iter()
            .map(|chat| {
                vec![
                    clip(chat.name.as_deref().unwrap_or(&chat.reference), 28),
                    chat.chat_id
                        .map_or_else(|| "-".to_string(), |id| id.to_string()),
                    clip(&opt(&chat.title), 28),
                    chat.phase.clone().unwrap_or_else(|| "-".to_string())
                        + if chat.paused { " (paused)" } else { "" },
                    yes_no(chat.enabled),
                    yes_no(chat.local_only),
                    chat.tags.join(","),
                    chat.messages.to_string(),
                    opt_time(chat.last_at),
                ]
            })
            .collect();
        table(
            &[
                "chat",
                "id",
                "title",
                "phase",
                "on",
                "local",
                "tags",
                "messages",
                "last message",
            ],
            &rows,
        )
    })
}

async fn toggle(
    context: &Context,
    reference: Option<String>,
    action: &str,
) -> Result<(), CliError> {
    let value = match &reference {
        Some(reference) => {
            context
                .client
                .post(&["v1", "chats", reference, action], None)
                .await?
        }
        None => {
            context
                .client
                .post(&["v1", "collector", action], None)
                .await?
        }
    };
    let scope = reference.unwrap_or_else(|| "the collector".to_string());
    context.show(value, |_: Accepted| format!("{action}: {scope}"))
}

async fn set(context: &Context, reference: &str, assignments: &[String]) -> Result<(), CliError> {
    let mut patch = UpdateChat::default();
    for assignment in assignments {
        let (key, value) = assignment
            .split_once('=')
            .ok_or_else(|| CliError::usage(format!("`{assignment}` is not KEY=VALUE")))?;
        let boolean = |text: &str| -> Result<bool, CliError> {
            text.parse()
                .map_err(|_| CliError::usage(format!("{key} is `true` or `false`")))
        };
        match key.trim() {
            "local_only" => patch.local_only = Some(boolean(value.trim())?),
            "enabled" => patch.enabled = Some(boolean(value.trim())?),
            "tags" => {
                patch.tags = Some(
                    value
                        .split(',')
                        .map(str::trim)
                        .filter(|tag| !tag.is_empty())
                        .map(str::to_string)
                        .collect(),
                );
            }
            "lang_hint" => patch.lang_hint = Some(value.trim().to_string()),
            "name" => patch.name = Some(value.trim().to_string()),
            other => {
                return Err(CliError::usage(format!(
                    "unknown setting `{other}`; use local_only, tags, lang_hint, enabled or name"
                )));
            }
        }
    }
    let value = context
        .client
        .call(
            Target::Api,
            Method::PATCH,
            &["v1", "chats", reference],
            &[],
            Some(to_value(&patch)?),
            SHORT,
        )
        .await?;
    context.show(value, |chat: ChatView| {
        format!("updated {}", describe(&chat))
    })
}

#[cfg(test)]
mod tests;

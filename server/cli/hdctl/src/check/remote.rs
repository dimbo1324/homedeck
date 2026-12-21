//! The calls `hdctl check` makes, typed. The control API answers about the stack and removes
//! the chat; the agent searches and answers. Nothing here prints.

use reqwest::Method;
use serde_json::json;
use server_common::api::{
    AskRequest, AskResponse, ChatView, SearchPage, SelfcheckPurge, StatusReport, ToolCallResponse,
};
use server_common::selfcheck::CHAT_ID;

use crate::client::{Client, LONG, SHORT, Target, decode};
use crate::error::CliError;

pub(crate) async fn status(client: &Client) -> Result<StatusReport, CliError> {
    decode(client.get(&["v1", "status"], &[]).await?)
}

/// The invented chat as the library lists it, when the indexer has made it.
pub(crate) async fn the_chat(client: &Client) -> Result<Option<ChatView>, CliError> {
    let chats: Vec<ChatView> = decode(client.get(&["v1", "chats"], &[]).await?)?;
    Ok(chats.into_iter().find(|chat| chat.chat_id == Some(CHAT_ID)))
}

pub(crate) async fn purge(client: &Client) -> Result<SelfcheckPurge, CliError> {
    decode(
        client
            .post(
                &["v1", "selfcheck", "purge"],
                Some(json!({ "confirm": true })),
            )
            .await?,
    )
}

pub(crate) async fn search(client: &Client, query: &str) -> Result<SearchPage, CliError> {
    let answer = client
        .call(
            Target::Agent,
            Method::POST,
            &["v1", "tools", "search_messages"],
            &[],
            Some(json!({ "args": {
                "query": query,
                "chats": [CHAT_ID.to_string()],
                "hide_duplicates": false,
                "limit": 10,
            } })),
            SHORT,
        )
        .await?;
    let response: ToolCallResponse = decode(answer)?;
    decode(response.result)
}

/// The question is limited to the invented chat, so a real chat that happens to match cannot
/// be what the agent cites, and it skips the semantic cache, so a model really answers.
pub(crate) async fn ask(client: &Client, question: &str) -> Result<AskResponse, CliError> {
    let body = AskRequest {
        question: question.to_string(),
        period: None,
        chats: vec![CHAT_ID.to_string()],
        tags: Vec::new(),
        conversation_id: None,
        fresh: true,
    };
    let answer = client
        .call(
            Target::Agent,
            Method::POST,
            &["v1", "ask"],
            &[],
            Some(serde_json::to_value(&body).map_err(CliError::other)?),
            LONG,
        )
        .await?;
    decode(answer)
}

#[cfg(test)]
mod tests;

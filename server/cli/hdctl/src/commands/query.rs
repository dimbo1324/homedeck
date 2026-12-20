use reqwest::Method;
use serde_json::{Value, json};
use server_common::api::{AskRequest, AskResponse, HotItem, SearchPage, ToolCallResponse};

use super::Context;
use crate::args::{AskArgs, SearchArgs};
use crate::client::{LONG, SHORT, Target, decode};
use crate::error::CliError;
use crate::output::{clip, table, time};

async fn tool(context: &Context, name: &str, args: Value) -> Result<Value, CliError> {
    let answer = context
        .client
        .call(
            Target::Agent,
            Method::POST,
            &["v1", "tools", name],
            &[],
            Some(json!({ "args": args })),
            SHORT,
        )
        .await?;
    if context.json {
        return Ok(answer);
    }
    Ok(decode::<ToolCallResponse>(answer)?.result)
}

pub(crate) async fn search(context: &Context, args: SearchArgs) -> Result<(), CliError> {
    let mut arguments = json!({ "query": args.query, "limit": args.limit });
    if let Some(period) = args.period {
        arguments["period"] = json!(period);
    }
    if let Some(chat) = args.chat {
        arguments["chats"] = json!([chat]);
    }
    let result = tool(context, "search_messages", arguments).await?;
    context.show(result, |page: SearchPage| {
        if page.hits.is_empty() {
            return "Nothing found.".to_string();
        }
        let rows: Vec<Vec<String>> = page
            .hits
            .iter()
            .map(|hit| {
                vec![
                    time(hit.date),
                    clip(&hit.chat_title, 24),
                    hit.kind.clone(),
                    clip(&hit.snippet, 90),
                    hit.link.clone().unwrap_or_else(|| "-".to_string()),
                ]
            })
            .collect();
        let mut out = table(&["date", "chat", "kind", "snippet", "link"], &rows);
        if let Some(total) = page.total_estimate {
            out.push_str(&format!(
                "\n{} shown of about {total}, {} ms",
                page.hits.len(),
                page.took_ms
            ));
        }
        out
    })
}

pub(crate) async fn ask(context: &Context, args: AskArgs) -> Result<(), CliError> {
    let body = AskRequest {
        question: args.question,
        period: args.period,
        chats: args.chat.into_iter().collect(),
        tags: Vec::new(),
        conversation_id: None,
        fresh: false,
    };
    let value = context
        .client
        .call(
            Target::Agent,
            Method::POST,
            &["v1", "ask"],
            &[],
            Some(serde_json::to_value(&body).map_err(CliError::other)?),
            LONG,
        )
        .await?;
    context.show(value, |answer: AskResponse| {
        let mut out = answer.answer_md.clone();
        if !answer.citations.is_empty() {
            out.push_str("\n\nSources:");
            for citation in &answer.citations {
                out.push_str(&format!(
                    "\n[{}] {}, {}{}",
                    citation.n,
                    clip(&citation.chat_title, 40),
                    time(citation.date),
                    citation
                        .link
                        .as_ref()
                        .map(|link| format!(" {link}"))
                        .unwrap_or_default()
                ));
            }
        }
        if !answer.unverified_citations.is_empty() {
            out.push_str(&format!(
                "\n\nWarning: the answer cites {} that no tool returned.",
                answer.unverified_citations.join(", ")
            ));
        }
        out.push_str(&format!(
            "\n\n({}{}, {} tool calls, {} ms)",
            answer.model,
            if answer.cached { ", cached" } else { "" },
            answer.tool_calls,
            answer.took_ms
        ));
        out
    })
}

pub(crate) async fn hot(context: &Context, period: &str) -> Result<(), CliError> {
    if !matches!(period, "day" | "week" | "month") {
        return Err(CliError::usage("the period is day, week or month"));
    }
    let result = tool(context, "hot_topics", json!({ "period": period })).await?;
    context.show(result, |value: Value| {
        let items: Vec<HotItem> = match value {
            Value::Array(_) => serde_json::from_value(value).unwrap_or_default(),
            Value::Object(ref map) => map
                .get("items")
                .and_then(|items| serde_json::from_value(items.clone()).ok())
                .unwrap_or_default(),
            _ => Vec::new(),
        };
        if items.is_empty() {
            return "No hot topics for that period.".to_string();
        }
        let rows: Vec<Vec<String>> = items
            .iter()
            .map(|item| {
                vec![
                    format!("{:.2}", item.score),
                    item.item_type.clone(),
                    clip(&item.title, 60),
                    item.messages.to_string(),
                    item.authors.to_string(),
                    clip(&item.chats.join(", "), 30),
                ]
            })
            .collect();
        table(
            &["score", "type", "title", "msgs", "authors", "chats"],
            &rows,
        )
    })
}

#[cfg(test)]
mod tests;

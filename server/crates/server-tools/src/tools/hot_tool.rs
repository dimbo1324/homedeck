use std::collections::HashMap;

use async_trait::async_trait;
use serde::Deserialize;
use serde_json::{Value, json};
use server_common::api::HotItem;
use sqlx::FromRow;

use super::{DATA_RULE, period_json, schema_chats, schema_period, schema_tags};
use crate::args::{bounded, flex_string, flex_strings, flex_usize, parse};
use crate::context::{Access, ToolContext};
use crate::error::Result;
use crate::privacy;
use crate::registry::{Tool, ToolOutcome, ToolSpec};
use crate::scope::narrowed_access;

const FETCH_FACTOR: i64 = 4;
const TITLE_CHARS: usize = 140;

pub(super) struct HotTopics;

#[derive(Deserialize, Default)]
#[serde(default)]
struct Args {
    #[serde(deserialize_with = "flex_string")]
    period: Option<String>,
    #[serde(deserialize_with = "flex_strings")]
    chats: Vec<String>,
    #[serde(deserialize_with = "flex_strings")]
    tags: Vec<String>,
    #[serde(deserialize_with = "flex_usize")]
    k: Option<usize>,
}

#[derive(FromRow)]
struct StoredItem {
    item_type: String,
    item_id: String,
    score: f64,
    features: Value,
}

#[derive(FromRow)]
struct Window {
    period_from: jiff_sqlx::Timestamp,
    period_to: jiff_sqlx::Timestamp,
}

fn chat_ids_of(item: &StoredItem) -> Option<Vec<i64>> {
    if let Some(ids) = item.features.get("chat_ids").and_then(Value::as_array) {
        return Some(ids.iter().filter_map(Value::as_i64).collect());
    }
    if item.item_type == "thread" {
        return item
            .item_id
            .split_once(':')
            .and_then(|(chat, _)| chat.parse().ok())
            .map(|chat| vec![chat]);
    }
    None
}

fn allowed(access: &Access, item: &StoredItem) -> bool {
    match access {
        Access::All => true,
        Access::Only(_) => chat_ids_of(item)
            .is_some_and(|ids| !ids.is_empty() && ids.iter().all(|id| access.allows(*id))),
    }
}

async fn titles(
    ctx: &ToolContext,
    items: &[StoredItem],
) -> Result<HashMap<(String, String), String>> {
    let mut out = HashMap::new();
    let of_type = |kind: &str| {
        items
            .iter()
            .filter(|item| item.item_type == kind)
            .collect::<Vec<_>>()
    };

    let topics: Vec<i64> = of_type("topic")
        .iter()
        .filter_map(|item| item.item_id.parse().ok())
        .collect();
    if !topics.is_empty() {
        let rows: Vec<(i64, String)> =
            sqlx::query_as("SELECT topic_id, label FROM topics WHERE topic_id = ANY($1)")
                .bind(topics)
                .fetch_all(&ctx.env.pool)
                .await?;
        for (id, label) in rows {
            out.insert(("topic".to_string(), id.to_string()), label);
        }
    }

    let (mut chat_ids, mut thread_ids) = (Vec::new(), Vec::new());
    for item in of_type("thread") {
        if let Some((chat, thread)) = item.item_id.split_once(':')
            && let (Ok(chat), Ok(thread)) = (chat.parse::<i64>(), thread.parse::<i64>())
        {
            chat_ids.push(chat);
            thread_ids.push(thread);
        }
    }
    if !chat_ids.is_empty() {
        let rows: Vec<(i64, i64, Option<String>)> = sqlx::query_as(
            "SELECT t.chat_id, t.thread_id, m.text FROM threads t
             JOIN unnest($1::bigint[], $2::bigint[]) AS k(chat_id, thread_id)
               ON k.chat_id = t.chat_id AND k.thread_id = t.thread_id
             JOIN messages m ON m.chat_id = t.chat_id AND m.msg_id = t.root_msg_id",
        )
        .bind(chat_ids)
        .bind(thread_ids)
        .fetch_all(&ctx.env.pool)
        .await?;
        for (chat, thread, text) in rows {
            out.insert(
                ("thread".to_string(), format!("{chat}:{thread}")),
                text.unwrap_or_default(),
            );
        }
    }

    let clusters: Vec<i64> = of_type("dup_cluster")
        .iter()
        .filter_map(|item| item.item_id.parse().ok())
        .collect();
    if !clusters.is_empty() {
        let rows: Vec<(i64, Option<String>)> = sqlx::query_as(
            "SELECT d.cluster_id, m.text FROM dup_clusters d
             JOIN messages m ON m.chat_id = d.first_chat_id AND m.msg_id = d.first_msg_id
             WHERE d.cluster_id = ANY($1)",
        )
        .bind(clusters)
        .fetch_all(&ctx.env.pool)
        .await?;
        for (id, text) in rows {
            out.insert(
                ("dup_cluster".to_string(), id.to_string()),
                text.unwrap_or_default(),
            );
        }
    }
    Ok(out)
}

fn number(features: &Value, key: &str) -> i64 {
    features
        .get(key)
        .and_then(Value::as_f64)
        .map_or(0, |value| value.round() as i64)
}

#[async_trait]
impl Tool for HotTopics {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "hot_topics".to_string(),
            description: format!(
                "The hottest discussions, topics and widely repeated posts of a period, ranked by \
                 the analytics service's score (volume, number of people, replies, reach, spread \
                 across chats, deviation from the usual level), with their metrics. The ranking is \
                 computed on a schedule; if none is stored for the period the answer says so. \
                 {DATA_RULE}"
            ),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "period": schema_period(),
                    "chats": schema_chats(),
                    "tags": schema_tags(),
                    "k": { "type": "integer", "minimum": 1, "maximum": 20, "default": 7 }
                },
                "additionalProperties": false
            }),
        }
    }

    async fn call(&self, ctx: &ToolContext, args: Value) -> Result<ToolOutcome> {
        let args: Args = parse(args)?;
        let access =
            narrowed_access(&ctx.access().await?, &ctx.env.pool, &args.chats, &args.tags).await?;
        let period = match ctx.period(args.period.as_deref())? {
            Some(period) => period,
            None => ctx.resolve_period("week")?,
        };
        let k = bounded(args.k, 7, 1, 20);

        let window: Option<Window> = sqlx::query_as(
            "SELECT period_from, period_to FROM hot_items
             WHERE period_from < $2 AND period_to > $1
             GROUP BY period_from, period_to
             ORDER BY extract(epoch FROM least(period_to, $2) - greatest(period_from, $1))
                      / NULLIF(extract(epoch FROM greatest(period_to, $2) - least(period_from, $1)), 0) DESC NULLS LAST,
                      max(computed_at) DESC
             LIMIT 1",
        )
        .bind(server_db::to_db(period.from))
        .bind(server_db::to_db(period.to))
        .fetch_optional(&ctx.env.pool)
        .await?;
        let Some(window) = window else {
            return Ok(ToolOutcome::new(json!({
                "period": period_json(ctx, &period),
                "items": [],
                "note": "no hot topics have been computed for this period yet; the analytics service computes them on a schedule",
            })));
        };

        let fetched: Vec<StoredItem> = sqlx::query_as(
            "SELECT item_type, item_id, score, features FROM hot_items
             WHERE period_from = $1 AND period_to = $2 ORDER BY score DESC LIMIT $3",
        )
        .bind(window.period_from)
        .bind(window.period_to)
        .bind(i64::try_from(k).unwrap_or(7) * FETCH_FACTOR)
        .fetch_all(&ctx.env.pool)
        .await?;
        let kept: Vec<StoredItem> = fetched
            .into_iter()
            .filter(|item| allowed(&access, item))
            .take(k)
            .collect();
        let titles = titles(ctx, &kept).await?;

        let mut chat_titles: HashMap<i64, String> = HashMap::new();
        let all_chats: Vec<i64> = kept.iter().filter_map(chat_ids_of).flatten().collect();
        if !all_chats.is_empty() {
            let rows: Vec<(i64, Option<String>, Option<String>)> = sqlx::query_as(
                "SELECT chat_id, title, username FROM chats WHERE chat_id = ANY($1)",
            )
            .bind(all_chats.clone())
            .fetch_all(&ctx.env.pool)
            .await?;
            for (id, title, username) in rows {
                let name = title
                    .or(username.map(|u| format!("@{u}")))
                    .unwrap_or_else(|| id.to_string());
                chat_titles.insert(id, privacy::label(&name));
            }
        }

        let items: Vec<HotItem> = kept
            .iter()
            .map(|item| {
                let title = item
                    .features
                    .get("title")
                    .and_then(Value::as_str)
                    .map(str::to_string)
                    .or_else(|| {
                        titles
                            .get(&(item.item_type.clone(), item.item_id.clone()))
                            .cloned()
                    })
                    .map(|text| privacy::line(&text, TITLE_CHARS))
                    .unwrap_or_default();
                let chats = chat_ids_of(item)
                    .unwrap_or_default()
                    .iter()
                    .filter_map(|id| chat_titles.get(id).cloned())
                    .collect();
                let sample_links = item
                    .features
                    .get("sample_links")
                    .and_then(Value::as_array)
                    .map(|links| {
                        links
                            .iter()
                            .filter_map(Value::as_str)
                            .filter(|link| link.starts_with("https://t.me/"))
                            .map(str::to_string)
                            .collect()
                    })
                    .unwrap_or_default();
                HotItem {
                    item_type: item.item_type.clone(),
                    item_id: item.item_id.clone(),
                    title,
                    score: (item.score * 1000.0).round() / 1000.0,
                    messages: number(&item.features, "msgs"),
                    authors: number(&item.features, "authors"),
                    chats,
                    z_trend: item.features.get("z_trend").and_then(Value::as_f64),
                    sample_links,
                }
            })
            .collect();

        Ok(ToolOutcome::new(json!({
            "period": period_json(ctx, &period),
            "computed_for": {
                "from": server_db::from_db(window.period_from),
                "to": server_db::from_db(window.period_to),
            },
            "items": items,
        }))
        .with_chats(kept.iter().filter_map(chat_ids_of).flatten().collect()))
    }
}

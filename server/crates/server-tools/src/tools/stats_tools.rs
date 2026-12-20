use async_trait::async_trait;
use jiff::SignedDuration;
use knowledge_core::period::Period;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{FromRow, Postgres, QueryBuilder};

use super::{DATA_RULE, period_json, schema_chats, schema_period, schema_tags};
use crate::args::{bounded, flex_i64, flex_string, flex_strings, flex_usize, parse};
use crate::context::ToolContext;
use crate::error::{Result, ToolError};
use crate::privacy;
use crate::registry::{Tool, ToolOutcome, ToolSpec};
use crate::scope::narrowed_access;
use crate::search::filters::{self, FilterSpec};

const MAX_BUCKETS: usize = 400;

pub(super) struct MessageStats;
pub(super) struct TopicTimeline;

#[derive(FromRow)]
struct StatRow {
    bucket: String,
    label: Option<String>,
    messages: i64,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Group {
    Day,
    Week,
    Chat,
    Topic,
}

impl Group {
    fn parse(text: Option<&str>, default: Self) -> Result<Self> {
        match text.map(|text| text.trim().to_ascii_lowercase()).as_deref() {
            None | Some("") => Ok(default),
            Some("day") => Ok(Self::Day),
            Some("week") => Ok(Self::Week),
            Some("chat") => Ok(Self::Chat),
            Some("topic") => Ok(Self::Topic),
            Some(_) => Err(ToolError::invalid("`group_by` is day, week, chat or topic")),
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Day => "day",
            Self::Week => "week",
            Self::Chat => "chat",
            Self::Topic => "topic",
        }
    }
}

fn day_bounds(ctx: &ToolContext, period: Option<&Period>) -> (Option<String>, Option<String>) {
    let Some(period) = period else {
        return (None, None);
    };
    let zone = &ctx.env.zone;
    let first = period.from.to_zoned(zone.clone()).date().to_string();
    let last_instant = period
        .to
        .checked_sub(SignedDuration::from_secs(1))
        .unwrap_or(period.to);
    let last = last_instant.to_zoned(zone.clone()).date().to_string();
    (Some(first), Some(last))
}

async fn from_daily(
    ctx: &ToolContext,
    group: Group,
    ids: Option<Vec<i64>>,
    period: Option<&Period>,
    limit: usize,
) -> Result<Vec<StatRow>> {
    let (first, last) = day_bounds(ctx, period);
    let (bucket, label, join, grouping, order) = match group {
        Group::Day => (
            "to_char(d.day, 'YYYY-MM-DD')",
            "NULL::text",
            "",
            "d.day",
            "1",
        ),
        Group::Week => (
            "to_char(date_trunc('week', d.day::timestamp), 'YYYY-MM-DD')",
            "NULL::text",
            "",
            "date_trunc('week', d.day::timestamp)",
            "1",
        ),
        _ => (
            "d.chat_id::text",
            "COALESCE(c.title, c.username, d.chat_id::text)",
            "LEFT JOIN chats c ON c.chat_id = d.chat_id",
            "d.chat_id, c.title, c.username",
            "3 DESC, 1",
        ),
    };
    let sql = format!(
        "SELECT {bucket} AS bucket, {label} AS label, sum(d.messages)::bigint AS messages \
         FROM chat_daily d {join} \
         WHERE ($1::bigint[] IS NULL OR d.chat_id = ANY($1)) \
           AND ($2::text IS NULL OR d.day >= $2::date) \
           AND ($3::text IS NULL OR d.day <= $3::date) \
         GROUP BY {grouping} ORDER BY {order} LIMIT $4"
    );
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(ids)
        .bind(first)
        .bind(last)
        .bind(i64::try_from(limit).unwrap_or(100))
        .fetch_all(&ctx.env.pool)
        .await?)
}

async fn from_messages(
    ctx: &ToolContext,
    group: Group,
    filter: &crate::pg_query::Fragment,
    limit: usize,
) -> Result<Vec<StatRow>> {
    let zone = ctx.env.zone.iana_name().unwrap_or("UTC").to_string();
    let mut builder: QueryBuilder<Postgres> = QueryBuilder::new("SELECT ");
    let (grouped, ordered) = match group {
        Group::Day => {
            builder.push("to_char((m.date AT TIME ZONE ");
            builder.push_bind(zone);
            builder.push(")::date, 'YYYY-MM-DD') AS bucket, NULL::text AS label, count(*)::bigint AS messages FROM messages m WHERE ");
            ("", "1")
        }
        Group::Week => {
            builder.push("to_char(date_trunc('week', m.date AT TIME ZONE ");
            builder.push_bind(zone);
            builder.push("), 'YYYY-MM-DD') AS bucket, NULL::text AS label, count(*)::bigint AS messages FROM messages m WHERE ");
            ("", "1")
        }
        Group::Chat => {
            builder.push(
                "m.chat_id::text AS bucket, COALESCE(c.title, c.username, m.chat_id::text) AS label, \
                 count(*)::bigint AS messages FROM messages m LEFT JOIN chats c ON c.chat_id = m.chat_id WHERE ",
            );
            (", 2", "3 DESC, 1")
        }
        Group::Topic => {
            builder.push(
                "t.topic_id::text AS bucket, t.label AS label, count(*)::bigint AS messages \
                 FROM messages m \
                 JOIN message_topics mt ON mt.chat_id = m.chat_id AND mt.msg_id = m.msg_id \
                 JOIN topics t ON t.topic_id = mt.topic_id WHERE ",
            );
            (", 2", "3 DESC, 1")
        }
    };
    filter.push_into(&mut builder);
    builder.push(format!(" GROUP BY 1{grouped} ORDER BY {ordered} LIMIT "));
    builder.push_bind(i64::try_from(limit).unwrap_or(100));
    Ok(builder.build_query_as().fetch_all(&ctx.env.pool).await?)
}

fn rows_json(rows: Vec<StatRow>) -> (Vec<Value>, i64) {
    let total = rows.iter().map(|row| row.messages).sum();
    let items = rows
        .into_iter()
        .map(|row| match row.label {
            Some(label) => json!({ "bucket": row.bucket, "label": privacy::label(&label), "messages": row.messages }),
            None => json!({ "bucket": row.bucket, "messages": row.messages }),
        })
        .collect();
    (items, total)
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct StatsArgs {
    #[serde(deserialize_with = "flex_string")]
    query: Option<String>,
    #[serde(deserialize_with = "flex_string")]
    period: Option<String>,
    #[serde(deserialize_with = "flex_strings")]
    chats: Vec<String>,
    #[serde(deserialize_with = "flex_strings")]
    tags: Vec<String>,
    #[serde(deserialize_with = "flex_string")]
    group_by: Option<String>,
    #[serde(deserialize_with = "flex_usize")]
    limit: Option<usize>,
}

#[async_trait]
impl Tool for MessageStats {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "message_stats".to_string(),
            description: format!(
                "Exact counts of messages by day, week, chat or topic, optionally only those \
                 matching a query (same syntax as search_messages). Use it for 'when / where was \
                 X discussed most' and for activity over time. Days and weeks are in the owner's \
                 time zone; weeks start on Monday. {DATA_RULE}"
            ),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "query": { "type": "string", "maxLength": 1000 },
                    "period": schema_period(),
                    "chats": schema_chats(),
                    "tags": schema_tags(),
                    "group_by": { "type": "string", "enum": ["day", "week", "chat", "topic"], "default": "day" },
                    "limit": { "type": "integer", "minimum": 1, "maximum": MAX_BUCKETS, "default": 100 }
                },
                "additionalProperties": false
            }),
        }
    }

    async fn call(&self, ctx: &ToolContext, args: Value) -> Result<ToolOutcome> {
        let args: StatsArgs = parse(args)?;
        let group = Group::parse(args.group_by.as_deref(), Group::Day)?;
        let limit = bounded(args.limit, 100, 1, MAX_BUCKETS);
        let access =
            narrowed_access(&ctx.access().await?, &ctx.env.pool, &args.chats, &args.tags).await?;
        let period = ctx.period(args.period.as_deref())?;
        let query = args.query.unwrap_or_default();
        let plain = query.trim().is_empty() && group != Group::Topic;
        let rows = if plain {
            from_daily(
                ctx,
                group,
                access.ids().map(<[i64]>::to_vec),
                period.as_ref(),
                limit,
            )
            .await?
        } else {
            let built = filters::build(
                ctx,
                FilterSpec {
                    query: &query,
                    period: period.as_ref(),
                    access: &access,
                    types: &[],
                },
            )
            .await?;
            from_messages(ctx, group, &built.strict, limit).await?
        };
        let chats = if group == Group::Chat {
            rows.iter()
                .filter_map(|row| row.bucket.parse::<i64>().ok())
                .collect()
        } else {
            access.ids().map(<[i64]>::to_vec).unwrap_or_default()
        };
        let (items, total) = rows_json(rows);
        Ok(ToolOutcome::new(json!({
            "group_by": group.name(),
            "period": period.as_ref().map(|period| period_json(ctx, period)),
            "total": total,
            "rows": items,
        }))
        .with_chats(chats))
    }
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct TimelineArgs {
    #[serde(deserialize_with = "flex_string")]
    query: Option<String>,
    #[serde(deserialize_with = "flex_i64")]
    topic_id: Option<i64>,
    #[serde(deserialize_with = "flex_string")]
    period: Option<String>,
    #[serde(deserialize_with = "flex_string")]
    granularity: Option<String>,
    #[serde(deserialize_with = "flex_strings")]
    chats: Vec<String>,
    #[serde(deserialize_with = "flex_strings")]
    tags: Vec<String>,
}

#[derive(FromRow)]
struct TopicRow {
    label: String,
    keywords: Vec<String>,
    size: i32,
}

#[async_trait]
impl Tool for TopicTimeline {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "topic_timeline".to_string(),
            description: format!(
                "How much a subject was discussed over time: message counts per day or week for \
                 a topic cluster (`topic_id`, from hot_topics or message_stats) or for a search \
                 query. Shows when a subject started, peaked and faded. {DATA_RULE}"
            ),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "query": { "type": "string", "maxLength": 1000, "description": "Search query (same syntax as search_messages). Give this or topic_id." },
                    "topic_id": { "type": "integer" },
                    "period": schema_period(),
                    "granularity": { "type": "string", "enum": ["day", "week"], "default": "week" },
                    "chats": schema_chats(),
                    "tags": schema_tags()
                },
                "additionalProperties": false
            }),
        }
    }

    async fn call(&self, ctx: &ToolContext, args: Value) -> Result<ToolOutcome> {
        let args: TimelineArgs = parse(args)?;
        let group = Group::parse(args.granularity.as_deref(), Group::Week)?;
        if !matches!(group, Group::Day | Group::Week) {
            return Err(ToolError::invalid("`granularity` is day or week"));
        }
        let access =
            narrowed_access(&ctx.access().await?, &ctx.env.pool, &args.chats, &args.tags).await?;
        let period = ctx.period(args.period.as_deref())?;
        let query = args.query.unwrap_or_default();
        if args.topic_id.is_none() && query.trim().is_empty() {
            return Err(ToolError::invalid("give a `query` or a `topic_id`"));
        }
        let built = filters::build(
            ctx,
            FilterSpec {
                query: &query,
                period: period.as_ref(),
                access: &access,
                types: &[],
            },
        )
        .await?;

        let mut subject = json!({ "query": privacy::label(&query) });
        let rows: Vec<StatRow> = if let Some(topic_id) = args.topic_id {
            let topic: TopicRow =
                sqlx::query_as("SELECT label, keywords, size FROM topics WHERE topic_id = $1")
                    .bind(topic_id)
                    .fetch_optional(&ctx.env.pool)
                    .await?
                    .ok_or_else(|| {
                        ToolError::not_found(format!("topic {topic_id} does not exist"))
                    })?;
            subject = json!({
                "topic_id": topic_id,
                "label": privacy::label(&topic.label),
                "keywords": topic.keywords.iter().map(|word| privacy::label(word)).collect::<Vec<_>>(),
                "size": topic.size,
            });
            let zone = ctx.env.zone.iana_name().unwrap_or("UTC").to_string();
            let mut builder: QueryBuilder<Postgres> = QueryBuilder::new("SELECT ");
            let truncate = if group == Group::Day {
                "m.date AT TIME ZONE "
            } else {
                "date_trunc('week', m.date AT TIME ZONE "
            };
            builder.push("to_char(");
            if group == Group::Day {
                builder.push("(");
                builder.push(truncate);
                builder.push_bind(zone);
                builder.push(")::date");
            } else {
                builder.push(truncate);
                builder.push_bind(zone);
                builder.push(")");
            }
            builder.push(
                ", 'YYYY-MM-DD') AS bucket, NULL::text AS label, count(*)::bigint AS messages \
                 FROM messages m JOIN message_topics mt ON mt.chat_id = m.chat_id AND mt.msg_id = m.msg_id \
                 WHERE mt.topic_id = ",
            );
            builder.push_bind(topic_id);
            builder.push(" AND ");
            built.strict.push_into(&mut builder);
            builder.push(" GROUP BY 1 ORDER BY 1 LIMIT ");
            builder.push_bind(i64::try_from(MAX_BUCKETS).unwrap_or(400));
            builder.build_query_as().fetch_all(&ctx.env.pool).await?
        } else {
            from_messages(ctx, group, &built.strict, MAX_BUCKETS).await?
        };

        let peak = rows
            .iter()
            .max_by_key(|row| row.messages)
            .map(|row| json!({ "bucket": row.bucket, "messages": row.messages }));
        let (items, total) = rows_json(rows);
        Ok(ToolOutcome::new(json!({
            "subject": subject,
            "granularity": group.name(),
            "period": period.as_ref().map(|period| period_json(ctx, period)),
            "total": total,
            "peak": peak,
            "buckets": items,
        }))
        .with_chats(access.ids().map(<[i64]>::to_vec).unwrap_or_default()))
    }
}

use async_trait::async_trait;
use serde::Deserialize;
use serde_json::{Value, json};

use super::{DATA_RULE, schema_chats, schema_period, schema_tags};
use crate::args::{bounded, flex_bool, flex_string, flex_strings, flex_usize, parse};
use crate::context::ToolContext;
use crate::error::{Result, ToolError};
use crate::registry::{Tool, ToolOutcome, ToolSpec};
use crate::scope::narrowed_access;
use crate::search::{self, SearchParams, Sort};

const MAX_OFFSET: usize = 1000;

pub(super) struct SearchMessages;
pub(super) struct SemanticSearch;

#[derive(Deserialize, Default)]
#[serde(default)]
struct SearchArgs {
    #[serde(deserialize_with = "flex_string")]
    query: Option<String>,
    #[serde(deserialize_with = "flex_string")]
    period: Option<String>,
    #[serde(deserialize_with = "flex_strings")]
    chats: Vec<String>,
    #[serde(deserialize_with = "flex_strings")]
    tags: Vec<String>,
    #[serde(deserialize_with = "flex_strings")]
    types: Vec<String>,
    #[serde(deserialize_with = "flex_bool")]
    hide_duplicates: Option<bool>,
    #[serde(deserialize_with = "flex_string")]
    sort: Option<String>,
    #[serde(deserialize_with = "flex_usize")]
    limit: Option<usize>,
    #[serde(deserialize_with = "flex_usize")]
    offset: Option<usize>,
}

#[async_trait]
impl Tool for SearchMessages {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "search_messages".to_string(),
            description: format!(
                "Search the archived Telegram messages: keywords, near spellings and meaning \
                 together. Each hit has a citation marker in `ref` ([c:<chat_id>:<msg_id>]), the \
                 chat, the date, a snippet with the match in «», a link and how many other copies \
                 of the text exist. Query syntax: words (all must match), \"exact phrases\", \
                 -excluded, OR, brackets, and filters chat: from: since: until: on: period: has: \
                 is: topic: lang: len: (for example has:link is:reply). Give the period in the \
                 user's own words. A link with link_public=false opens only for a member of the \
                 chat and must not be put in anything public. {DATA_RULE}"
            ),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "query": { "type": "string", "maxLength": 1000, "description": "May be empty to list the messages of the period and chats." },
                    "period": schema_period(),
                    "chats": schema_chats(),
                    "tags": schema_tags(),
                    "types": { "type": "array", "items": { "type": "string", "enum": ["text", "voice", "photo", "link", "document", "video", "sticker"] }, "description": "Only these kinds of message." },
                    "hide_duplicates": { "type": "boolean", "default": true, "description": "Show only the earliest copy of a repeated text, with the number of other copies." },
                    "sort": { "type": "string", "enum": ["relevance", "newest", "oldest"], "default": "relevance" },
                    "limit": { "type": "integer", "minimum": 1, "maximum": 50, "default": 20 },
                    "offset": { "type": "integer", "minimum": 0, "default": 0 }
                },
                "additionalProperties": false
            }),
        }
    }

    async fn call(&self, ctx: &ToolContext, args: Value) -> Result<ToolOutcome> {
        let args: SearchArgs = parse(args)?;
        let config = &ctx.env.config.search;
        let access =
            narrowed_access(&ctx.access().await?, &ctx.env.pool, &args.chats, &args.tags).await?;
        let params = SearchParams {
            query: args.query.unwrap_or_default(),
            period: ctx.period(args.period.as_deref())?,
            access,
            types: args.types,
            hide_duplicates: args.hide_duplicates.unwrap_or(true),
            sort: Sort::parse(args.sort.as_deref())?,
            limit: bounded(args.limit, 20, 1, config.max_results),
            offset: args.offset.unwrap_or(0).min(MAX_OFFSET),
        };
        let result = search::hybrid(ctx, params).await?;
        Ok(ToolOutcome::new(result.value)
            .with_sources(result.sources)
            .with_chats(result.chats))
    }
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct SemanticArgs {
    #[serde(deserialize_with = "flex_string")]
    question: Option<String>,
    #[serde(deserialize_with = "flex_string")]
    period: Option<String>,
    #[serde(deserialize_with = "flex_strings")]
    chats: Vec<String>,
    #[serde(deserialize_with = "flex_strings")]
    tags: Vec<String>,
    #[serde(deserialize_with = "flex_usize")]
    k: Option<usize>,
}

#[async_trait]
impl Tool for SemanticSearch {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "semantic_search".to_string(),
            description: format!(
                "Find messages by meaning, not by words: the nearest to the question, even when \
                 they share no keyword with it (other wording, other language). Use it when \
                 search_messages finds nothing or the question is vague. Hits are shaped like \
                 search_messages hits. {DATA_RULE}"
            ),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "question": { "type": "string", "minLength": 1, "maxLength": 1000 },
                    "period": schema_period(),
                    "chats": schema_chats(),
                    "tags": schema_tags(),
                    "k": { "type": "integer", "minimum": 1, "maximum": 50, "default": 10 }
                },
                "required": ["question"],
                "additionalProperties": false
            }),
        }
    }

    async fn call(&self, ctx: &ToolContext, args: Value) -> Result<ToolOutcome> {
        let args: SemanticArgs = parse(args)?;
        let question = args
            .question
            .as_deref()
            .map(str::trim)
            .filter(|question| !question.is_empty())
            .ok_or_else(|| ToolError::invalid("`question` is required"))?
            .to_string();
        let access =
            narrowed_access(&ctx.access().await?, &ctx.env.pool, &args.chats, &args.tags).await?;
        let limit = bounded(args.k, 10, 1, ctx.env.config.search.max_results);
        let period = ctx.period(args.period.as_deref())?;
        let result = search::semantic(ctx, &question, period, access, limit).await?;
        Ok(ToolOutcome::new(result.value)
            .with_sources(result.sources)
            .with_chats(result.chats))
    }
}

//! A query as one SQL condition over a row of `messages`.
//!
//! The condition holds the whole meaning. `phrases` is a full-text expression every matching
//! row is sure to satisfy, so it can only narrow the search down; `range` is the part about
//! chats and dates, which the date indexes answer.

use rusqlite::types::Value;

use super::{Expr, FilterName, Query, QueryError};
use crate::period::{PeriodContext, ResolvedPeriod, resolve};

/// The trigram index knows nothing shorter.
const TRIGRAM: usize = 3;

#[derive(Debug)]
pub(crate) struct Compiled {
    pub condition: String,
    pub params: Vec<Value>,
    pub range: String,
    pub range_params: Vec<Value>,
    pub phrases: Option<String>,
    /// Whether any word is looked for, not only filters.
    pub has_text: bool,
    pub periods: Vec<String>,
}

impl Compiled {
    /// Whether chats or dates narrow the query down.
    pub(crate) fn has_range(&self) -> bool {
        !self.range_params.is_empty()
    }
}

/// How the names a query uses are turned into what the index stores. Each says what is wrong
/// with a name it does not know.
pub(crate) struct Resolvers<'a> {
    pub chat: &'a dyn Fn(&str) -> Result<i64, String>,
    pub topic: &'a dyn Fn(&str) -> Result<String, String>,
}

struct Compiler<'a> {
    context: &'a PeriodContext,
    resolvers: &'a Resolvers<'a>,
    params: Vec<Value>,
    has_text: bool,
    sees_deleted: bool,
    sees_service: bool,
    periods: Vec<String>,
}

pub(crate) fn compile(
    query: &Query,
    context: &PeriodContext,
    resolvers: &Resolvers<'_>,
) -> Result<Compiled, QueryError> {
    let mut compiler = Compiler {
        context,
        resolvers,
        params: Vec::new(),
        has_text: false,
        sees_deleted: false,
        sees_service: false,
        periods: Vec::new(),
    };
    let (ranges, rest): (Vec<&Expr>, Vec<&Expr>) =
        query.terms.iter().partition(|term| is_range(term));
    let range = compiler.all(&ranges)?;
    let range_params = compiler.params.clone();
    let mut parts = vec![range.clone(), compiler.all(&rest)?];
    if !compiler.sees_deleted {
        parts.push("m.deleted = 0".to_string());
    }
    if !compiler.sees_service {
        parts.push("m.service IS NULL".to_string());
    }
    let phrases: Vec<String> = query.terms.iter().filter_map(phrases).collect();
    Ok(Compiled {
        condition: parts.join(" AND "),
        params: compiler.params,
        range,
        range_params,
        phrases: (!phrases.is_empty()).then(|| phrases.join(" AND ")),
        has_text: compiler.has_text,
        periods: compiler.periods,
    })
}

fn is_range(term: &Expr) -> bool {
    matches!(
        term,
        Expr::Filter {
            name: FilterName::Chat
                | FilterName::Since
                | FilterName::Until
                | FilterName::On
                | FilterName::Period,
            ..
        }
    )
}

/// A full-text expression implied by `expr`, when there is one. Every phrase is quoted and
/// its quotes doubled, so nothing typed can become FTS5 syntax.
fn phrases(expr: &Expr) -> Option<String> {
    match expr {
        Expr::Text(key) => {
            (key.chars().count() >= TRIGRAM).then(|| format!("\"{}\"", key.replace('"', "\"\"")))
        }
        Expr::And(terms) => {
            let found: Vec<String> = terms.iter().filter_map(phrases).collect();
            (!found.is_empty()).then(|| format!("({})", found.join(" AND ")))
        }
        Expr::Or(options) => {
            let found: Option<Vec<String>> = options.iter().map(phrases).collect();
            found.map(|found| format!("({})", found.join(" OR ")))
        }
        Expr::Not(_) | Expr::Filter { .. } => None,
    }
}

impl Compiler<'_> {
    fn all(&mut self, terms: &[&Expr]) -> Result<String, QueryError> {
        if terms.is_empty() {
            return Ok("1".to_string());
        }
        let parts: Vec<String> = terms
            .iter()
            .map(|term| self.expr(term))
            .collect::<Result<_, _>>()?;
        Ok(format!("({})", parts.join(" AND ")))
    }

    fn expr(&mut self, expr: &Expr) -> Result<String, QueryError> {
        match expr {
            Expr::Text(key) => {
                self.has_text = true;
                self.params.push(Value::from(key.clone()));
                Ok("instr(m.folded, ?) > 0".to_string())
            }
            Expr::Not(inner) => Ok(format!("NOT ({})", self.expr(inner)?)),
            Expr::And(terms) => self.all(&terms.iter().collect::<Vec<_>>()),
            Expr::Or(options) => {
                let parts: Vec<String> = options
                    .iter()
                    .map(|option| self.expr(option))
                    .collect::<Result<_, _>>()?;
                Ok(format!("({})", parts.join(" OR ")))
            }
            Expr::Filter {
                name,
                value,
                position,
            } => self
                .filter(*name, value)
                .map_err(|message| QueryError::new(message, *position)),
        }
    }

    fn number(&mut self, sql: &str, value: i64) -> Result<String, String> {
        self.params.push(Value::from(value));
        Ok(sql.to_string())
    }

    fn period(&mut self, value: &str) -> Result<ResolvedPeriod, String> {
        resolve(value, self.context).ok_or_else(|| {
            "this period is not understood; write it like 2026-11-01..2026-11-10, 7d or \
             \"last week\""
                .to_string()
        })
    }

    fn filter(&mut self, name: FilterName, value: &str) -> Result<String, String> {
        match name {
            FilterName::Chat => {
                let chat_id = (self.resolvers.chat)(value)?;
                self.number("m.chat_id = ?", chat_id)
            }
            FilterName::From => {
                let sender = value
                    .parse()
                    .map_err(|_| "a sender is given by a numeric id".to_string())?;
                // `IS`, so that excluding a sender keeps messages without one.
                self.number("m.sender_id IS ?", sender)
            }
            FilterName::Since => {
                let period = self.period(value)?;
                self.number("m.date >= ?", period.since.0)
            }
            FilterName::Until => {
                let period = self.period(value)?;
                self.number("m.date < ?", period.since.0)
            }
            FilterName::On | FilterName::Period => {
                let period = self.period(value)?;
                self.periods.push(period.label);
                self.params.push(Value::from(period.since.0));
                self.number("(m.date >= ? AND m.date < ?)", period.until.0)
            }
            FilterName::Has => {
                let media = match value.to_lowercase().as_str() {
                    "link" => return Ok("m.has_link = 1".to_string()),
                    "media" => return Ok("m.media_type IS NOT NULL".to_string()),
                    "photo" => "photo",
                    "video" => "video",
                    "voice" => "voice",
                    "audio" => "audio",
                    "document" => "document",
                    "sticker" => "sticker",
                    "video-note" => "video_note",
                    _ => {
                        return Err("has: knows link, media, photo, video, voice, audio, \
                                    document, sticker and video-note"
                            .to_string());
                    }
                };
                self.params.push(Value::from(media.to_string()));
                Ok("m.media_type IS ?".to_string())
            }
            FilterName::Is => Ok(match value.to_lowercase().as_str() {
                "reply" => "m.reply_to IS NOT NULL",
                "forward" => "m.forwarded = 1",
                "edited" => "m.edited = 1",
                "service" => {
                    self.sees_service = true;
                    "m.service IS NOT NULL"
                }
                "deleted" => {
                    self.sees_deleted = true;
                    "m.deleted = 1"
                }
                "thread-start" => {
                    "(m.thread_id = m.msg_id AND EXISTS (SELECT 1 FROM messages r \
                     WHERE r.chat_id = m.chat_id AND r.thread_id = m.thread_id \
                     AND r.msg_id <> m.msg_id))"
                }
                _ => {
                    return Err("is: knows reply, forward, service, edited, deleted and \
                                thread-start"
                        .to_string());
                }
            }
            .to_string()),
            FilterName::Len => {
                let digits = value.trim_start_matches(['<', '>', '=']);
                let operator = match &value[..value.len() - digits.len()] {
                    "" => "=",
                    known @ (">" | "<" | ">=" | "<=" | "=") => known,
                    _ => return Err("len: is written like len:>200".to_string()),
                };
                let length = digits
                    .parse::<u32>()
                    .map_err(|_| "len: is written like len:>200".to_string())?;
                self.number(&format!("m.text_len {operator} ?"), i64::from(length))
            }
            FilterName::Topic => {
                let topic = (self.resolvers.topic)(value)?;
                self.params.push(Value::from(topic));
                Ok("m.id IN (SELECT message_id FROM topic_hits WHERE topic = ?)".to_string())
            }
            FilterName::Lang => Err("languages are not available yet".to_string()),
        }
    }
}

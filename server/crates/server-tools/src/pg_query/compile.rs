//! The query language of homedeck-knowledge compiled for Postgres. The meaning mirrors the
//! desktop's compiler: words are all required, `-word` excludes, `OR` and brackets group, and
//! the filters narrow. `until:X` means before the start of X, as on the desktop.

use std::collections::HashMap;

use jiff::Timestamp;
use jiff::tz::TimeZone;
use knowledge_core::period::{Period, resolve_period};
use knowledge_core::query::{Expr, FilterName, Query};

use super::request::{has_link, has_media, media_is};
use super::{Bind, Fragment};
use crate::scope::escape_like;

#[derive(Debug)]
pub(crate) struct CompileError {
    pub message: String,
    pub position: Option<usize>,
}

impl std::fmt::Display for CompileError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.message)?;
        match self.position {
            Some(position) => write!(formatter, " (character {position})"),
            None => Ok(()),
        }
    }
}

pub(crate) struct CompileInput<'a> {
    pub now: Timestamp,
    pub zone: &'a TimeZone,
    pub chats: &'a HashMap<String, Vec<i64>>,
}

#[derive(Debug, Clone)]
pub(crate) struct Compiled {
    /// The whole meaning of the query.
    pub strict: Fragment,
    /// The filters and the exclusions only: the words are left to the fuzzy lists (trigram,
    /// vector), which find what the keyword match would miss.
    pub relaxed: Fragment,
    /// Whether any word is looked for, not only filters and exclusions.
    pub has_text: bool,
    pub periods: Vec<String>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Strict,
    FiltersOnly,
}

pub(crate) fn compile(query: &Query, input: &CompileInput<'_>) -> Result<Compiled, CompileError> {
    let (strict, has_text, periods) = Compiler::new(input, Mode::Strict).run(query)?;
    let (relaxed, _, _) = Compiler::new(input, Mode::FiltersOnly).run(query)?;
    Ok(Compiled {
        strict,
        relaxed,
        has_text,
        periods,
    })
}

struct Compiler<'a> {
    input: &'a CompileInput<'a>,
    mode: Mode,
    periods: Vec<String>,
    has_text: bool,
    /// The query has a word that is not a stop word: stop words beside it restrict nothing.
    has_content_word: bool,
}

/// A single word that every language's index drops ("de", "и", "the"). Required as a word, it
/// would miss every message indexed in the language that drops it.
fn is_stop_word(key: &str) -> bool {
    !key.contains(char::is_whitespace)
        && knowledge_core::terms::is_stop_word(&knowledge_core::text::search_key(key))
}

fn has_content_word(expr: &Expr) -> bool {
    match expr {
        Expr::Text(key) => !is_stop_word(key),
        Expr::And(items) | Expr::Or(items) => items.iter().any(has_content_word),
        Expr::Not(_) | Expr::Filter { .. } => false,
    }
}

fn visibility(expr: &Expr, deleted: &mut bool, service: &mut bool) {
    match expr {
        Expr::Filter {
            name: FilterName::Is,
            value,
            ..
        } => match value.to_lowercase().as_str() {
            "deleted" => *deleted = true,
            "service" => *service = true,
            _ => {}
        },
        Expr::And(items) | Expr::Or(items) => {
            items
                .iter()
                .for_each(|item| visibility(item, deleted, service));
        }
        Expr::Not(inner) => visibility(inner, deleted, service),
        Expr::Text(_) | Expr::Filter { .. } => {}
    }
}

fn wants_substring(key: &str) -> bool {
    if !key.chars().any(char::is_alphanumeric) {
        return true;
    }
    !key.contains(char::is_whitespace) && (2..=5).contains(&key.chars().count())
}

fn text_condition(key: &str) -> Fragment {
    let phrase: String = key.chars().filter(|c| *c != '"').collect();
    let phrase = phrase.trim();
    let mut options = Vec::new();
    if !phrase.is_empty() {
        options.push(
            Fragment::sql("m.tsv @@ hd_query(")
                .bind(Bind::Text(format!("\"{phrase}\"")))
                .text(")"),
        );
    }
    if wants_substring(key) {
        options.push(
            Fragment::sql("m.text ILIKE '%' || ")
                .bind(Bind::Text(escape_like(key)))
                .text(" || '%'"),
        );
    }
    Fragment::any(options)
}

fn compare_time(operator: &str, at: Timestamp) -> Fragment {
    Fragment::sql(format!("m.date {operator} ")).bind(Bind::Time(at))
}

impl<'a> Compiler<'a> {
    fn new(input: &'a CompileInput<'a>, mode: Mode) -> Self {
        Self {
            input,
            mode,
            periods: Vec::new(),
            has_text: false,
            has_content_word: false,
        }
    }

    fn run(mut self, query: &Query) -> Result<(Fragment, bool, Vec<String>), CompileError> {
        self.has_content_word = query.terms.iter().any(has_content_word);
        let (mut deleted, mut service) = (false, false);
        let mut parts = Vec::new();
        for term in &query.terms {
            visibility(term, &mut deleted, &mut service);
            parts.push(self.expr(term, false)?);
        }
        if !deleted {
            parts.push(Fragment::sql("m.deleted_at IS NULL"));
        }
        if !service {
            parts.push(Fragment::sql("m.service IS NULL"));
        }
        Ok((Fragment::all(parts), self.has_text, self.periods))
    }

    fn expr(&mut self, expr: &Expr, negated: bool) -> Result<Fragment, CompileError> {
        match expr {
            Expr::Text(key) => {
                if !negated {
                    self.has_text = true;
                }
                if self.has_content_word && is_stop_word(key) {
                    // Neither required nor excluded: under a negation FALSE becomes TRUE.
                    return Ok(Fragment::sql(if negated { "FALSE" } else { "TRUE" }));
                }
                if self.mode == Mode::FiltersOnly && !negated {
                    Ok(Fragment::truth())
                } else {
                    Ok(text_condition(key))
                }
            }
            Expr::Not(inner) => Ok(self.expr(inner, !negated)?.not()),
            Expr::And(items) => Ok(Fragment::all(self.exprs(items, negated)?)),
            Expr::Or(items) => Ok(Fragment::any(self.exprs(items, negated)?)),
            Expr::Filter {
                name,
                value,
                position,
            } => self.filter(*name, value).map_err(|message| CompileError {
                message,
                position: *position,
            }),
        }
    }

    fn exprs(&mut self, items: &[Expr], negated: bool) -> Result<Vec<Fragment>, CompileError> {
        items.iter().map(|item| self.expr(item, negated)).collect()
    }

    fn period(&self, value: &str) -> Result<Period, String> {
        resolve_period(value, self.input.now, self.input.zone).ok_or_else(|| {
            "this period is not understood; write it like 2026-11-01..2026-11-10, 7d or \
             \"last week\""
                .to_string()
        })
    }

    fn filter(&mut self, name: FilterName, value: &str) -> Result<Fragment, String> {
        match name {
            FilterName::Chat => {
                let ids = self
                    .input
                    .chats
                    .get(value)
                    .ok_or_else(|| "this chat is not known".to_string())?;
                Ok(Fragment::sql("m.chat_id = ANY(")
                    .bind(Bind::Ints(ids.clone()))
                    .text(")"))
            }
            FilterName::From => {
                let sender: i64 = value
                    .trim()
                    .parse()
                    .map_err(|_| "a sender is given by a numeric id".to_string())?;
                Ok(Fragment::sql("m.sender_id = ").bind(Bind::Int(sender)))
            }
            FilterName::Since => Ok(compare_time(">=", self.period(value)?.from)),
            FilterName::Until => Ok(compare_time("<", self.period(value)?.from)),
            FilterName::On | FilterName::Period => {
                let period = self.period(value)?;
                self.periods.push(period.label.clone());
                Ok(Fragment::all(vec![
                    compare_time(">=", period.from),
                    compare_time("<", period.to),
                ]))
            }
            FilterName::Has => has_filter(value),
            FilterName::Is => is_filter(value),
            FilterName::Lang => {
                Ok(Fragment::sql("m.lang = ").bind(Bind::Text(value.trim().to_lowercase())))
            }
            FilterName::Len => len_filter(value),
            FilterName::Topic => Ok(topic_filter(value.trim())),
        }
    }
}

fn has_filter(value: &str) -> Result<Fragment, String> {
    Ok(match value.to_lowercase().as_str() {
        "link" => has_link(),
        "media" => has_media(),
        "photo" => media_is(&["photo"]),
        "video" => media_is(&["video"]),
        "voice" => media_is(&["voice"]),
        "audio" => media_is(&["audio"]),
        "document" => media_is(&["document"]),
        "sticker" => media_is(&["sticker"]),
        "video-note" | "video_note" => media_is(&["video_note"]),
        _ => {
            return Err(
                "has: knows link, media, photo, video, voice, audio, document, sticker and \
                 video-note"
                    .to_string(),
            );
        }
    })
}

fn is_filter(value: &str) -> Result<Fragment, String> {
    Ok(match value.to_lowercase().as_str() {
        "reply" => Fragment::sql("m.reply_to IS NOT NULL"),
        "forward" | "forwarded" => Fragment::sql("m.forwarded"),
        "edited" => Fragment::sql("m.edit_date IS NOT NULL"),
        "service" => Fragment::sql("m.service IS NOT NULL"),
        "deleted" => Fragment::sql("m.deleted_at IS NOT NULL"),
        "thread-start" => Fragment::sql(
            "EXISTS (SELECT 1 FROM threads th WHERE th.chat_id = m.chat_id \
             AND th.root_msg_id = m.msg_id AND th.msg_count > 1)",
        ),
        _ => {
            return Err(
                "is: knows reply, forward, service, edited, deleted and thread-start".to_string(),
            );
        }
    })
}

fn len_filter(value: &str) -> Result<Fragment, String> {
    let digits = value.trim_start_matches(['<', '>', '=']);
    let operator = match &value[..value.len() - digits.len()] {
        "" | "=" => "=",
        ">" => ">",
        "<" => "<",
        ">=" => ">=",
        "<=" => "<=",
        _ => return Err("len: is written like len:>200".to_string()),
    };
    let length: u32 = digits
        .parse()
        .map_err(|_| "len: is written like len:>200".to_string())?;
    Ok(
        Fragment::sql(format!("char_length(m.text) {operator} "))
            .bind(Bind::Int(i64::from(length))),
    )
}

fn topic_filter(value: &str) -> Fragment {
    let base = "EXISTS (SELECT 1 FROM message_topics mt JOIN topics t ON t.topic_id = mt.topic_id \
                WHERE mt.chat_id = m.chat_id AND mt.msg_id = m.msg_id AND ";
    match value.parse::<i64>() {
        Ok(id) => Fragment::sql(format!("{base}t.topic_id = "))
            .bind(Bind::Int(id))
            .text(")"),
        Err(_) => Fragment::sql(format!("{base}t.label ILIKE '%' || "))
            .bind(Bind::Text(escape_like(value)))
            .text(" || '%')"),
    }
}

#[cfg(test)]
mod tests;

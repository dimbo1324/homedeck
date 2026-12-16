//! The query language: words, `"phrases"`, `-exclusions`, `OR`, brackets and `name:value`
//! filters.
//!
//! ```text
//! query   = and { ("OR" | "|") and }
//! and     = unary { unary }
//! unary   = ["-"] primary
//! primary = phrase | filter | word | "(" query ")"
//! ```
//!
//! A `name:` that is not a filter is an ordinary word, so `10:30` and a pasted address can be
//! searched for. Everything typed is text: it reaches SQLite as a bound value, or as a quoted
//! phrase, and never as syntax.

mod compile;

use homedeck_chats::textnorm::search_key;

pub(crate) use compile::{Compiled, Resolvers, compile};

pub const MAX_QUERY_CHARS: usize = 2000;
const MAX_TERMS: usize = 100;
const MAX_DEPTH: usize = 32;

/// What is wrong with a query, and at which character (from 1) when that is known.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QueryError {
    pub message: String,
    pub position: Option<usize>,
}

impl QueryError {
    pub(crate) fn new(message: impl Into<String>, position: Option<usize>) -> Self {
        Self {
            message: message.into(),
            position,
        }
    }

    pub(crate) fn empty() -> Self {
        Self::new("the query is empty", None)
    }
}

impl std::fmt::Display for QueryError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.message)?;
        match self.position {
            Some(position) => write!(formatter, " (character {position})"),
            None => Ok(()),
        }
    }
}

impl std::error::Error for QueryError {}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FilterName {
    Chat,
    From,
    Since,
    Until,
    On,
    Period,
    Has,
    Is,
    Topic,
    Lang,
    Len,
}

impl FilterName {
    fn parse(name: &str) -> Option<Self> {
        Some(match name.to_ascii_lowercase().as_str() {
            "chat" => Self::Chat,
            "from" => Self::From,
            "since" => Self::Since,
            "until" => Self::Until,
            "on" => Self::On,
            "period" => Self::Period,
            "has" => Self::Has,
            "is" => Self::Is,
            "topic" => Self::Topic,
            "lang" => Self::Lang,
            "len" => Self::Len,
            _ => return None,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Expr {
    And(Vec<Expr>),
    Or(Vec<Expr>),
    Not(Box<Expr>),
    /// The search key of a word or phrase.
    Text(String),
    Filter {
        name: FilterName,
        value: String,
        /// `None` for a filter that came from outside the text.
        position: Option<usize>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Query {
    /// All of these must hold.
    pub terms: Vec<Expr>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Token {
    Open,
    Close,
    Or,
    Minus,
    Text(String),
    Filter(FilterName, String),
}

impl Query {
    pub fn parse(text: &str) -> Result<Self, QueryError> {
        let tokens = tokens(text)?;
        if tokens.is_empty() {
            return Ok(Self { terms: Vec::new() });
        }
        let leaves = tokens
            .iter()
            .filter(|(token, _)| matches!(token, Token::Text(_) | Token::Filter(..)))
            .count();
        if leaves > MAX_TERMS {
            return Err(QueryError::new(
                format!("the query has more than {MAX_TERMS} words"),
                None,
            ));
        }
        let mut parser = Parser {
            tokens: &tokens,
            next: 0,
            end: text.chars().count() + 1,
        };
        let expr = parser.any_of(0)?;
        if let Some((_, position)) = parser.peek() {
            return Err(QueryError::new(
                "a closing bracket without an opening one",
                Some(*position),
            ));
        }
        Ok(Self {
            terms: match expr {
                Expr::And(terms) => terms,
                other => vec![other],
            },
        })
    }

    pub fn is_empty(&self) -> bool {
        self.terms.is_empty()
    }

    /// Adds `name:value` from outside the text.
    pub(crate) fn restrict(&mut self, name: &str, value: &str) {
        if let Some(name) = FilterName::parse(name) {
            self.terms.push(Expr::Filter {
                name,
                value: value.to_string(),
                position: None,
            });
        }
    }
}

fn tokens(text: &str) -> Result<Vec<(Token, usize)>, QueryError> {
    let chars: Vec<char> = text.chars().collect();
    if chars.len() > MAX_QUERY_CHARS {
        return Err(QueryError::new(
            format!("the query is longer than {MAX_QUERY_CHARS} characters"),
            None,
        ));
    }
    let mut found = Vec::new();
    let mut at = 0;
    while at < chars.len() {
        let position = at + 1;
        let next_is_space = chars.get(at + 1).is_none_or(|c| c.is_whitespace());
        match chars[at] {
            c if c.is_whitespace() => at += 1,
            '(' => {
                found.push((Token::Open, position));
                at += 1;
            }
            ')' => {
                found.push((Token::Close, position));
                at += 1;
            }
            '|' => {
                found.push((Token::Or, position));
                at += 1;
            }
            '"' => {
                let phrase = quoted(&chars, &mut at)?;
                push_text(&mut found, &phrase, position)?;
            }
            '-' if !next_is_space && !matches!(chars[at + 1], '-' | '|' | ')') => {
                found.push((Token::Minus, position));
                at += 1;
            }
            _ => {
                let word = word(&chars, &mut at);
                if word == "OR" {
                    found.push((Token::Or, position));
                    continue;
                }
                let filter = word
                    .split_once(':')
                    .and_then(|(name, value)| Some((FilterName::parse(name)?, value)));
                let Some((name, value)) = filter else {
                    push_text(&mut found, &word, position)?;
                    continue;
                };
                let mut value = value.to_string();
                if value.is_empty() && chars.get(at) == Some(&'"') {
                    value = quoted(&chars, &mut at)?;
                }
                if value.trim().is_empty() {
                    return Err(QueryError::new(
                        format!("'{word}' needs a value"),
                        Some(position),
                    ));
                }
                found.push((Token::Filter(name, value), position));
            }
        }
    }
    Ok(found)
}

fn push_text(
    found: &mut Vec<(Token, usize)>,
    text: &str,
    position: usize,
) -> Result<(), QueryError> {
    let key = search_key(text);
    if key.is_empty() {
        return Err(QueryError::new(
            "there is nothing to look for",
            Some(position),
        ));
    }
    found.push((Token::Text(key), position));
    Ok(())
}

/// The text between the quote at `at` and the next one.
fn quoted(chars: &[char], at: &mut usize) -> Result<String, QueryError> {
    let start = *at + 1;
    let Some(length) = chars[start..].iter().position(|c| *c == '"') else {
        return Err(QueryError::new("the closing quote is missing", Some(start)));
    };
    *at = start + length + 1;
    Ok(chars[start..start + length].iter().collect())
}

fn word(chars: &[char], at: &mut usize) -> String {
    let start = *at;
    while *at < chars.len() && !chars[*at].is_whitespace() && !"\"()|".contains(chars[*at]) {
        *at += 1;
    }
    chars[start..*at].iter().collect()
}

struct Parser<'a> {
    tokens: &'a [(Token, usize)],
    next: usize,
    end: usize,
}

impl Parser<'_> {
    fn peek(&self) -> Option<&(Token, usize)> {
        self.tokens.get(self.next)
    }

    fn position(&self) -> usize {
        self.peek().map_or(self.end, |(_, position)| *position)
    }

    fn take(&mut self, wanted: &Token) -> bool {
        let found = self.peek().is_some_and(|(token, _)| token == wanted);
        self.next += usize::from(found);
        found
    }

    fn any_of(&mut self, depth: usize) -> Result<Expr, QueryError> {
        if depth > MAX_DEPTH {
            return Err(QueryError::new(
                "too many brackets inside brackets",
                Some(self.position()),
            ));
        }
        let mut options = vec![self.all_of(depth)?];
        while self.take(&Token::Or) {
            options.push(self.all_of(depth)?);
        }
        Ok(single_or(options, Expr::Or))
    }

    fn all_of(&mut self, depth: usize) -> Result<Expr, QueryError> {
        let mut terms = Vec::new();
        while !matches!(self.peek(), None | Some((Token::Or | Token::Close, _))) {
            terms.push(self.unary(depth)?);
        }
        if terms.is_empty() {
            return Err(QueryError::new(
                "a word is missing here",
                Some(self.position()),
            ));
        }
        Ok(single_or(terms, Expr::And))
    }

    fn unary(&mut self, depth: usize) -> Result<Expr, QueryError> {
        if self.take(&Token::Minus) {
            return Ok(Expr::Not(Box::new(self.primary(depth)?)));
        }
        self.primary(depth)
    }

    fn primary(&mut self, depth: usize) -> Result<Expr, QueryError> {
        let position = self.position();
        let missing = || QueryError::new("a word is missing here", Some(position));
        let (token, _) = self.peek().cloned().ok_or_else(missing)?;
        self.next += 1;
        match token {
            Token::Text(key) => Ok(Expr::Text(key)),
            Token::Filter(name, value) => Ok(Expr::Filter {
                name,
                value,
                position: Some(position),
            }),
            Token::Open => {
                let inner = self.any_of(depth + 1)?;
                if !self.take(&Token::Close) {
                    return Err(QueryError::new(
                        "the closing bracket is missing",
                        Some(position),
                    ));
                }
                Ok(inner)
            }
            Token::Close | Token::Or | Token::Minus => Err(missing()),
        }
    }
}

fn single_or(mut items: Vec<Expr>, group: fn(Vec<Expr>) -> Expr) -> Expr {
    if items.len() == 1 {
        items.remove(0)
    } else {
        group(items)
    }
}

#[cfg(test)]
mod tests;

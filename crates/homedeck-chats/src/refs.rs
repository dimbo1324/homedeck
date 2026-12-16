//! The one parser of library references (`@name`, `t.me` links, invites, ids, exact
//! titles), ported from ChatImport's `refs.py`. Pure: the library, the offline selector and
//! the Telegram resolver all read a reference through [`parse_ref`], so they agree on which
//! references name the same chat.
//!
//! An invite hash is a join secret. It is reachable only through [`ParsedRef::value`]; its
//! `Debug` output and [`display_ref`] show the first three characters and nothing more.

use std::fmt;

use sha2::{Digest, Sha256};
use unicode_normalization::UnicodeNormalization;

use crate::textnorm::{casefold, decimal_digit_value, trim_python_space};

pub const CHANNEL_ID_BASE: i64 = 1_000_000_000_000;
pub const INVITE_VISIBLE_CHARS: usize = 3;
const DIGEST_HEX_CHARS: usize = 6;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RefKind {
    Public,
    Invite,
    Numeric,
    Title,
}

impl RefKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Public => "public",
            Self::Invite => "invite",
            Self::Numeric => "numeric",
            Self::Title => "title",
        }
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct ParsedRef {
    kind: RefKind,
    value: String,
    number: Option<i64>,
}

impl ParsedRef {
    fn new(kind: RefKind, value: &str, number: Option<i64>) -> Self {
        Self {
            kind,
            value: value.to_string(),
            number,
        }
    }

    pub fn kind(&self) -> RefKind {
        self.kind
    }

    /// The username, the invite hash (a secret: never show or log it), the digits as typed,
    /// or the title.
    pub fn value(&self) -> &str {
        &self.value
    }

    /// The marked chat id of a numeric reference.
    pub fn number(&self) -> Option<i64> {
        self.number
    }

    /// Equal for references that name the same chat: usernames ignore case, ids are
    /// numbers, titles are compared in NFC so composed and decomposed accents agree.
    pub fn identity(&self) -> String {
        match self.kind {
            RefKind::Public => format!("@{}", casefold(&self.value)),
            RefKind::Invite => format!("invite:{}", self.value),
            RefKind::Numeric => self.number.map_or_else(String::new, |n| n.to_string()),
            RefKind::Title => self.value.nfc().collect(),
        }
    }

    /// The case-folded username of a public reference.
    pub fn username(&self) -> Option<String> {
        (self.kind == RefKind::Public).then(|| casefold(&self.value))
    }
}

impl fmt::Debug for ParsedRef {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let value = if self.kind == RefKind::Invite {
            format!("{}...", visible_prefix(&self.value))
        } else {
            self.value.clone()
        };
        formatter
            .debug_struct("ParsedRef")
            .field("kind", &self.kind)
            .field("value", &value)
            .field("number", &self.number)
            .finish()
    }
}

fn visible_prefix(hash: &str) -> String {
    hash.chars().take(INVITE_VISIBLE_CHARS).collect()
}

fn strip_prefix_ignoring_case<'a>(text: &'a str, prefix: &str) -> Option<&'a str> {
    let mut characters = text.char_indices();
    for expected in prefix.chars() {
        let (_, found) = characters.next()?;
        let matches =
            found.to_ascii_lowercase() == expected || (expected == 's' && found == '\u{17F}');
        if !matches {
            return None;
        }
    }
    Some(characters.next().map_or("", |(index, _)| &text[index..]))
}

fn link_path(text: &str) -> Option<&str> {
    let mut rest = text;
    if let Some(after) = strip_prefix_ignoring_case(rest, "https://")
        .or_else(|| strip_prefix_ignoring_case(rest, "http://"))
    {
        rest = after;
    }
    if let Some(after) = strip_prefix_ignoring_case(rest, "www.") {
        rest = after;
    }
    let path = strip_prefix_ignoring_case(rest, "t.me/")
        .or_else(|| strip_prefix_ignoring_case(rest, "telegram.me/"))?;
    (!path.is_empty() && !path.contains('\n')).then_some(path)
}

/// Telegram's own limits for a public username.
const USERNAME_LENGTH: std::ops::RangeInclusive<usize> = 3..=32;

fn is_username(text: &str) -> bool {
    let mut bytes = text.bytes();
    USERNAME_LENGTH.contains(&text.len())
        && bytes
            .next()
            .is_some_and(|first| first.is_ascii_alphabetic())
        && bytes.all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
}

fn decimal_value(digits: &str) -> Option<i64> {
    if digits.is_empty() {
        return None;
    }
    let mut value: i64 = 0;
    for character in digits.chars() {
        let digit = decimal_digit_value(character)?;
        value = value.checked_mul(10)?.checked_add(i64::from(digit))?;
    }
    Some(value)
}

fn all_decimal_digits(text: &str) -> bool {
    !text.is_empty() && text.chars().all(|c| decimal_digit_value(c).is_some())
}

fn parse_path(path: &str, original: &str) -> ParsedRef {
    let path = path.split('?').next().unwrap_or("");
    let path = path.split('#').next().unwrap_or("");
    let segments: Vec<&str> = path.trim_matches('/').split('/').collect();
    let first = segments[0];
    let second = segments.get(1).copied().unwrap_or("");
    if first.chars().count() > 1 && first.starts_with('+') {
        return ParsedRef::new(RefKind::Invite, &first[1..], None);
    }
    if first.to_lowercase() == "joinchat" {
        return if second.is_empty() {
            ParsedRef::new(RefKind::Title, original, None)
        } else {
            ParsedRef::new(RefKind::Invite, second, None)
        };
    }
    if first == "c" && all_decimal_digits(second) {
        let number = decimal_value(second).and_then(|id| CHANNEL_ID_BASE.checked_add(id));
        return match number {
            Some(sum) => ParsedRef::new(RefKind::Numeric, second, Some(-sum)),
            None => ParsedRef::new(RefKind::Title, original, None),
        };
    }
    if is_username(first) {
        return ParsedRef::new(RefKind::Public, first, None);
    }
    ParsedRef::new(RefKind::Title, original, None)
}

fn parse_number(text: &str) -> Option<i64> {
    let (negative, digits) = text
        .strip_prefix('-')
        .map_or((false, text), |rest| (true, rest));
    let value = decimal_value(digits)?;
    Some(if negative { -value } else { value })
}

/// Reads a library reference. Total: anything that is not a link, a username or a number is
/// a title.
///
/// Differences from ChatImport, both on input Python cannot turn into an id: a `t.me/c/`
/// segment of digits that are not decimal digits (a superscript) raises there and is a
/// title here, and an id beyond 64 bits is a title here.
pub fn parse_ref(reference: &str) -> ParsedRef {
    let text = trim_python_space(reference);
    if let Some(path) = link_path(text) {
        return parse_path(path, text);
    }
    if let Some(name) = text.strip_prefix('@').filter(|name| is_username(name)) {
        return ParsedRef::new(RefKind::Public, name, None);
    }
    match parse_number(text) {
        Some(number) => ParsedRef::new(RefKind::Numeric, text, Some(number)),
        None => ParsedRef::new(RefKind::Title, text, None),
    }
}

/// The reference as it may be shown or stored outside `chats.toml`: an invite link is a
/// secret join token, so only its first characters are kept; `digest` adds a short hash that
/// tells two invites apart without revealing either.
pub fn display_ref(reference: &str, digest: bool) -> String {
    let parsed = parse_ref(reference);
    if parsed.kind != RefKind::Invite {
        return trim_python_space(reference).to_string();
    }
    let mut shown = format!("t.me/+{}...", visible_prefix(&parsed.value));
    if digest {
        let hash = Sha256::digest(parsed.value.as_bytes());
        let hex: String = hash.iter().map(|byte| format!("{byte:02x}")).collect();
        shown.push('#');
        shown.push_str(&hex[..DIGEST_HEX_CHARS]);
    }
    shown
}

/// Refs naming the same chat (`@Name`, `t.me/name`, `https://telegram.me/NAME?x=1`) share
/// one identity.
pub fn identity_of(reference: &str) -> String {
    parse_ref(reference).identity()
}

const LINK_BASE: &str = "https://t.me";

/// The address of a public chat on `t.me`.
pub fn public_link(username: &str) -> String {
    format!("{LINK_BASE}/{username}")
}

/// The address of a message on `t.me`: by username for a public chat, by channel id for a
/// private supergroup, none for a basic group.
pub fn message_link(chat_id: i64, username: Option<&str>, msg_id: i64) -> Option<String> {
    if let Some(username) = username.filter(|name| !name.is_empty()) {
        return Some(format!("{}/{msg_id}", public_link(username)));
    }
    (chat_id <= -CHANNEL_ID_BASE).then(|| {
        let channel = -(chat_id + CHANNEL_ID_BASE);
        format!("{LINK_BASE}/c/{channel}/{msg_id}")
    })
}

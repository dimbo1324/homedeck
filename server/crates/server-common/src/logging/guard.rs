//! The last line of defence for the privacy of logs (`contracts/logging/guard.json`). Code
//! is expected to log identifiers only; this makes a slip harmless: a field with a forbidden
//! name loses its value, a credential inside a string is cut out, a long value is cut short.

use std::sync::LazyLock;

use regex::Regex;
use serde_json::Value;

pub const REDACTED: &str = "<redacted>";
pub const MAX_VALUE_CHARS: usize = 500;

/// Sorted, for the binary search.
pub const FORBIDDEN_FIELDS: [&str; 17] = [
    "api_hash",
    "authorization",
    "body",
    "bot_token",
    "code",
    "invite",
    "invite_hash",
    "login_code",
    "message_text",
    "msg_text",
    "passwd",
    "password",
    "phone",
    "phone_number",
    "secret",
    "text",
    "token",
];

struct Pattern {
    /// Cheap test that spares most strings the regular expression.
    hint: &'static str,
    regex: Regex,
    with: &'static str,
}

static PATTERNS: LazyLock<Vec<Pattern>> = LazyLock::new(|| {
    [
        ("bot", r"\bbot\d{6,}:[A-Za-z0-9_-]{20,}", "bot<redacted>"),
        (
            "earer",
            r"(?i)\bbearer\s+[A-Za-z0-9._~+/=-]{8,}",
            "Bearer <redacted>",
        ),
        (
            "t.me/",
            r"(?i)(t\.me/(?:\+|joinchat/))[A-Za-z0-9_-]+",
            "${1}<redacted>",
        ),
        (
            "://",
            r"(?i)\b([a-z][a-z0-9+.-]*://)[^/\s:@]*:[^/\s@]+@",
            "${1}<redacted>@",
        ),
    ]
    .into_iter()
    .filter_map(|(hint, pattern, with)| {
        Regex::new(pattern)
            .ok()
            .map(|regex| Pattern { hint, regex, with })
    })
    .collect()
});

/// Cuts credentials out of a string and caps its length.
pub fn scrub(value: &str) -> String {
    let mut out = value.to_string();
    for pattern in PATTERNS.iter() {
        if out.contains(pattern.hint) || out.contains(&pattern.hint.to_ascii_uppercase()) {
            out = pattern.regex.replace_all(&out, pattern.with).into_owned();
        }
    }
    if let Some((cut, _)) = out.char_indices().nth(MAX_VALUE_CHARS) {
        out.truncate(cut);
        out.push('…');
    }
    out
}

/// What a field may carry into a log line.
pub fn guard(name: &str, value: Value) -> Value {
    if FORBIDDEN_FIELDS
        .binary_search(&name.to_ascii_lowercase().as_str())
        .is_ok()
    {
        return Value::String(REDACTED.to_string());
    }
    match value {
        Value::String(text) => Value::String(scrub(&text)),
        other => other,
    }
}

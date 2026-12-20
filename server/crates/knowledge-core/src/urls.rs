//! URLs in messages (spec F-LN-1): found in the text and in hidden `text_url` entities,
//! normalised (no `utm_*`, `fbclid`, `gclid`, fragment; lower-case host; no default port),
//! hashed, and recognised as `t.me` message links. The Python linker applies the same rules
//! (`python/common/homedeck_common/urls.py`); a change here is a change there.

use std::sync::OnceLock;

use regex::Regex;
use sha2::{Digest, Sha256};
use url::Url;

const TRACKING_PREFIXES: [&str; 1] = ["utm_"];
const TRACKING_KEYS: [&str; 9] = [
    "fbclid", "gclid", "yclid", "mc_cid", "mc_eid", "igshid", "si", "ref_src", "_hsenc",
];

fn url_pattern() -> &'static Regex {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    // A constant pattern.
    PATTERN.get_or_init(|| {
        Regex::new(r#"(?i)\b(?:https?://|www\.|t\.me/)[^\s<>"'«»]+"#).expect("a fixed pattern")
    })
}

pub fn looks_like_url(token: &str) -> bool {
    let lowered = token.to_ascii_lowercase();
    lowered.starts_with("http://")
        || lowered.starts_with("https://")
        || lowered.starts_with("www.")
        || lowered.starts_with("t.me/")
}

/// Every URL in a text, trailing punctuation removed, in order of appearance.
pub fn extract(text: &str) -> Vec<String> {
    url_pattern()
        .find_iter(text)
        .map(|found| {
            found
                .as_str()
                .trim_end_matches(['.', ',', ';', ':', '!', '?', ')', ']', '}'])
                .to_string()
        })
        .collect()
}

/// The normalised form of a URL, or `None` for something that is not an http(s) URL.
pub fn normalize(raw: &str) -> Option<String> {
    let with_scheme = if raw.to_ascii_lowercase().starts_with("http") {
        raw.to_string()
    } else {
        format!("https://{raw}")
    };
    let mut url = Url::parse(&with_scheme).ok()?;
    if !matches!(url.scheme(), "http" | "https") || url.host_str().is_none() {
        return None;
    }
    url.set_fragment(None);
    let kept: Vec<(String, String)> = url
        .query_pairs()
        .filter(|(key, _)| {
            let key = key.to_ascii_lowercase();
            !TRACKING_PREFIXES
                .iter()
                .any(|prefix| key.starts_with(prefix))
                && !TRACKING_KEYS.contains(&key.as_str())
        })
        .map(|(key, value)| (key.into_owned(), value.into_owned()))
        .collect();
    if kept.is_empty() {
        url.set_query(None);
    } else {
        url.query_pairs_mut().clear().extend_pairs(kept);
    }
    if url.port().is_some() && url.port() == url.port_or_known_default() {
        // A default port written out (`:443`) is the same resource; `Url` refuses this only
        // for schemes without ports, which http(s) are not.
        let _ = url.set_port(None);
    }
    let mut out = url.to_string();
    if url.path() == "/" && url.query().is_none() {
        out = out.trim_end_matches('/').to_string();
    }
    Some(out)
}

/// The key of a normalised URL in `links` and on the bus.
pub fn url_hash(normalized: &str) -> String {
    hex::encode(Sha256::digest(normalized.as_bytes()))
}

pub fn domain(normalized: &str) -> Option<String> {
    Url::parse(normalized)
        .ok()?
        .host_str()
        .map(|host| host.trim_start_matches("www.").to_ascii_lowercase())
}

/// A `t.me` link to a message: `t.me/<username>/<id>` or `t.me/c/<internal id>/<id>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TmeMessage {
    Public {
        username: String,
        msg_id: i64,
    },
    /// The channel id is the marked id without its `-100` prefix.
    Private {
        channel: i64,
        msg_id: i64,
    },
}

impl TmeMessage {
    /// The marked chat id of a private link, as the archive stores chat ids.
    pub fn private_chat_id(channel: i64) -> Option<i64> {
        format!("-100{channel}").parse().ok()
    }
}

/// Recognises a `t.me` message link; any other `t.me` URL (a chat, an invitation, a
/// sticker set) is `None` and is skipped without going to the network.
pub fn tme_message(normalized: &str) -> Option<TmeMessage> {
    let url = Url::parse(normalized).ok()?;
    let host = url.host_str()?.to_ascii_lowercase();
    if host != "t.me" && host != "telegram.me" {
        return None;
    }
    let segments: Vec<&str> = url.path_segments()?.filter(|s| !s.is_empty()).collect();
    match segments.as_slice() {
        ["c", channel, msg] | ["c", channel, _, msg] => Some(TmeMessage::Private {
            channel: channel.parse().ok()?,
            msg_id: msg.parse().ok()?,
        }),
        ["s", username, msg] => Some(TmeMessage::Public {
            username: username.to_ascii_lowercase(),
            msg_id: msg.parse().ok()?,
        }),
        [username, msg] | [username, _, msg] if !username.starts_with('+') => {
            Some(TmeMessage::Public {
                username: username.to_ascii_lowercase(),
                msg_id: msg.parse().ok()?,
            })
        }
        _ => None,
    }
}

pub fn is_telegram(normalized: &str) -> bool {
    matches!(domain(normalized).as_deref(), Some("t.me" | "telegram.me"))
}

#[cfg(test)]
mod tests;

//! Which addresses the application opens for the person who clicked "Open in Telegram".
//!
//! The webview has no permission to open an address; this command opens it from Rust, and
//! only when it is a link to one message: `https://t.me/<username>/<id>` or
//! `https://t.me/c/<id>/<id>`. A link comes from a message's text or from an archive that
//! somebody else wrote, so nothing else is trusted: no other scheme, host, port, user
//! name, query or fragment.

use crate::error::{CommandError, CommandResult, code};

const PREFIX: &str = "https://t.me/";
const USERNAME_MIN: usize = 3;
const USERNAME_MAX: usize = 32;
const LONGEST: usize = 128;

fn refuse() -> CommandError {
    CommandError::coded(
        code::BAD_TELEGRAM_LINK,
        "only a link to a message on t.me can be opened",
    )
}

fn is_number(part: &str) -> bool {
    !part.is_empty() && part.len() <= 19 && part.bytes().all(|byte| byte.is_ascii_digit())
}

fn is_username(part: &str) -> bool {
    (USERNAME_MIN..=USERNAME_MAX).contains(&part.len())
        && part
            .bytes()
            .next()
            .is_some_and(|byte| byte.is_ascii_alphabetic())
        && part
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
}

/// The address to open, as it was given, when it is one of the two accepted shapes.
pub fn checked_link(url: &str) -> CommandResult<&str> {
    if url.len() > LONGEST || !url.starts_with(PREFIX) {
        return Err(refuse());
    }
    let parts: Vec<&str> = url[PREFIX.len()..].split('/').collect();
    let accepted = match parts.as_slice() {
        ["c", chat, message] => is_number(chat) && is_number(message),
        [username, message] => is_username(username) && is_number(message),
        _ => false,
    };
    if accepted { Ok(url) } else { Err(refuse()) }
}

/// Checks the address, then hands it to `open`.
pub fn open_with(url: &str, open: impl FnOnce(&str) -> Result<(), String>) -> CommandResult<()> {
    let url = checked_link(url)?;
    open(url).map_err(CommandError::new)
}

/// Opens a link to one message in the person's browser or Telegram application.
#[tauri::command]
pub fn open_telegram_link(url: String) -> CommandResult<()> {
    open_with(&url, |url| {
        tauri_plugin_opener::open_url(url, None::<&str>).map_err(|error| error.to_string())
    })
}

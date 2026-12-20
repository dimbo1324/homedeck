//! The collector's settings: `telegram.json` laid over the server's defaults.
//!
//! homedeck's own defaults suit a desktop (names on, media off, collection off). The server
//! wants the opposite, so its defaults go under whatever the file says, key by key.

use std::path::{Path, PathBuf};

use homedeck_telegram::TelegramSettings;
use serde_json::{Value, json};

#[derive(Debug, thiserror::Error)]
pub(crate) enum SettingsError {
    #[error("could not read {path}: {source}")]
    Read {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("{path} is not a JSON object of settings")]
    NotAnObject { path: PathBuf },
    #[error("the settings are invalid: {0}")]
    Invalid(String),
}

fn server_defaults() -> Value {
    json!({
        "output": { "include_sender_names": false },
        "media": {
            "enabled": true,
            "types": ["voice", "video_note", "photo", "document", "audio"],
            "max_file_mb": 20
        },
        "backfill": { "max_parallel_chats": 1 },
        "recheck": { "daily_at": "04:00", "timezone": "America/Montevideo" },
        "collector": { "enabled": true }
    })
}

fn merge(base: &mut Value, overlay: Value) {
    match (base, overlay) {
        (Value::Object(base), Value::Object(overlay)) => {
            for (key, value) in overlay {
                match base.get_mut(&key) {
                    Some(existing) => merge(existing, value),
                    None => {
                        base.insert(key, value);
                    }
                }
            }
        }
        (slot, value) => *slot = value,
    }
}

fn read_overlay(path: &Path) -> Result<Option<Value>, SettingsError> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(source) => {
            return Err(SettingsError::Read {
                path: path.to_path_buf(),
                source,
            });
        }
    };
    let value: Value = serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|_| {
        SettingsError::NotAnObject {
            path: path.to_path_buf(),
        }
    })?;
    if value.is_object() {
        Ok(Some(value))
    } else {
        Err(SettingsError::NotAnObject {
            path: path.to_path_buf(),
        })
    }
}

/// Reads `telegram.json` (a missing file is the server defaults), forces collection on (the
/// daemon exists to collect; pausing is a command, not a setting) and applies `api_id` from
/// the Docker secret when there is one.
pub(crate) fn load(path: &Path, api_id: Option<i64>) -> Result<TelegramSettings, SettingsError> {
    let mut merged = serde_json::to_value(TelegramSettings::default())
        .map_err(|error| SettingsError::Invalid(error.to_string()))?;
    merge(&mut merged, server_defaults());
    if let Some(overlay) = read_overlay(path)? {
        merge(&mut merged, overlay);
    }
    let mut settings: TelegramSettings = serde_json::from_value(merged)
        .map_err(|error| SettingsError::Invalid(error.to_string()))?;
    settings.collector.enabled = true;
    if let Some(api_id) = api_id {
        settings.telegram.api_id = api_id;
    }
    settings
        .validate()
        .map_err(|error| SettingsError::Invalid(error.to_string()))?;
    Ok(settings)
}

#[cfg(test)]
mod tests;

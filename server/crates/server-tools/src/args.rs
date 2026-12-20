//! Reading a tool's arguments. Models are loose with types (a number written as a string, a
//! single value where a list was asked), so the readers here accept what is unambiguous and
//! refuse the rest with a message that names the field.

use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer};
use serde_json::Value;

use crate::error::{Result, ToolError};

pub(crate) fn parse<T: DeserializeOwned>(args: Value) -> Result<T> {
    let args = if args.is_null() {
        Value::Object(serde_json::Map::new())
    } else {
        args
    };
    serde_json::from_value(args).map_err(|error| ToolError::invalid(error.to_string()))
}

fn number_of(value: Value) -> std::result::Result<Option<i64>, String> {
    match value {
        Value::Null => Ok(None),
        Value::Number(number) => number
            .as_i64()
            .or_else(|| {
                number
                    .as_f64()
                    .filter(|f| f.fract() == 0.0)
                    .map(|f| f as i64)
            })
            .map(Some)
            .ok_or_else(|| "expected a whole number".to_string()),
        Value::String(text) if text.trim().is_empty() => Ok(None),
        Value::String(text) => text
            .trim()
            .parse::<i64>()
            .map(Some)
            .map_err(|_| "expected a whole number".to_string()),
        _ => Err("expected a whole number".to_string()),
    }
}

pub(crate) fn flex_i64<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> std::result::Result<Option<i64>, D::Error> {
    number_of(Value::deserialize(deserializer)?).map_err(serde::de::Error::custom)
}

pub(crate) fn flex_usize<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> std::result::Result<Option<usize>, D::Error> {
    match number_of(Value::deserialize(deserializer)?).map_err(serde::de::Error::custom)? {
        Some(number) => usize::try_from(number)
            .map(Some)
            .map_err(|_| serde::de::Error::custom("expected a non-negative number")),
        None => Ok(None),
    }
}

/// A string, or a number written where a string was asked (`chat: -1001234`).
pub(crate) fn flex_string<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> std::result::Result<Option<String>, D::Error> {
    match Value::deserialize(deserializer)? {
        Value::Null => Ok(None),
        Value::String(text) => Ok(Some(text)),
        Value::Number(number) => Ok(Some(number.to_string())),
        _ => Err(serde::de::Error::custom("expected a string")),
    }
}

/// A list, or one string where a list was asked.
pub(crate) fn flex_strings<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> std::result::Result<Vec<String>, D::Error> {
    match Value::deserialize(deserializer)? {
        Value::Null => Ok(Vec::new()),
        Value::String(text) => Ok(vec![text]),
        Value::Number(number) => Ok(vec![number.to_string()]),
        Value::Array(items) => items
            .into_iter()
            .map(|item| match item {
                Value::String(text) => Ok(text),
                Value::Number(number) => Ok(number.to_string()),
                _ => Err(serde::de::Error::custom("expected a list of strings")),
            })
            .collect(),
        _ => Err(serde::de::Error::custom("expected a list of strings")),
    }
}

/// A true or false, also written as the words `true` and `false`.
pub(crate) fn flex_bool<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> std::result::Result<Option<bool>, D::Error> {
    match Value::deserialize(deserializer)? {
        Value::Null => Ok(None),
        Value::Bool(flag) => Ok(Some(flag)),
        Value::String(text) => match text.trim().to_ascii_lowercase().as_str() {
            "true" | "yes" | "1" => Ok(Some(true)),
            "false" | "no" | "0" => Ok(Some(false)),
            _ => Err(serde::de::Error::custom("expected true or false")),
        },
        _ => Err(serde::de::Error::custom("expected true or false")),
    }
}

pub(crate) fn bounded(value: Option<usize>, default: usize, min: usize, max: usize) -> usize {
    value.unwrap_or(default).clamp(min, max)
}

/// A message named either by its marker `c:<chat_id>:<msg_id>` or by a chat and an id.
#[derive(Debug, Deserialize, Default)]
#[serde(default)]
pub(crate) struct MessageRef {
    #[serde(rename = "ref", deserialize_with = "flex_string")]
    pub reference: Option<String>,
    #[serde(deserialize_with = "flex_string")]
    pub chat: Option<String>,
    #[serde(deserialize_with = "flex_i64")]
    pub msg_id: Option<i64>,
}

pub(crate) enum Target {
    Marker { chat_id: i64, msg_id: i64 },
    Named { chat: String, msg_id: i64 },
}

impl MessageRef {
    pub(crate) fn target(&self) -> Result<Target> {
        if let Some(reference) = &self.reference {
            let inner = reference
                .trim()
                .trim_start_matches('[')
                .trim_end_matches(']');
            let mut parts = inner.strip_prefix("c:").unwrap_or(inner).splitn(2, ':');
            let chat_id = parts
                .next()
                .and_then(|part| part.trim().parse::<i64>().ok());
            let msg_id = parts
                .next()
                .and_then(|part| part.trim().parse::<i64>().ok());
            return match (chat_id, msg_id) {
                (Some(chat_id), Some(msg_id)) => Ok(Target::Marker { chat_id, msg_id }),
                _ => Err(ToolError::invalid(
                    "`ref` is written like c:-1001234567890:4821, as the tools return it",
                )),
            };
        }
        match (&self.chat, self.msg_id) {
            (Some(chat), Some(msg_id)) => Ok(Target::Named {
                chat: chat.clone(),
                msg_id,
            }),
            _ => Err(ToolError::invalid(
                "name the message with `ref` (c:<chat_id>:<msg_id>) or with `chat` and `msg_id`",
            )),
        }
    }
}

#[cfg(test)]
mod tests;

use axum::Json;
use axum::body::Bytes;
use axum::extract::{FromRequest, FromRequestParts, Query, Request};
use axum::http::request::Parts;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::Value;
use server_common::api::Confirm;

use crate::failure::ApiFailure;

const MAX_TAGS: usize = 20;
const MAX_TAG_CHARS: usize = 40;
const MAX_NAME_CHARS: usize = 120;
const MAX_AUDIT_STRING_CHARS: usize = 500;

/// A JSON body whose rejection is an `ApiError` that never echoes the body (a parse error
/// can quote a value, and a value may be a code or a password).
pub(crate) struct ApiJson<T>(pub(crate) T);

impl<S, T> FromRequest<S> for ApiJson<T>
where
    S: Send + Sync,
    T: DeserializeOwned,
{
    type Rejection = ApiFailure;

    async fn from_request(request: Request, state: &S) -> Result<Self, Self::Rejection> {
        Json::<T>::from_request(request, state)
            .await
            .map(|Json(value)| Self(value))
            .map_err(|_| {
                ApiFailure::bad_request("the request body is not valid JSON for this endpoint")
            })
    }
}

pub(crate) struct ApiQuery<T>(pub(crate) T);

impl<S, T> FromRequestParts<S> for ApiQuery<T>
where
    S: Send + Sync,
    T: DeserializeOwned,
{
    type Rejection = ApiFailure;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        Query::<T>::from_request_parts(parts, state)
            .await
            .map(|Query(value)| Self(value))
            .map_err(|_| ApiFailure::bad_request("the query string is not valid for this endpoint"))
    }
}

#[derive(Debug, Default, Deserialize)]
pub(crate) struct ConfirmQuery {
    #[serde(default)]
    pub(crate) confirm: bool,
}

/// Whether a body carries `"confirm": true`. A body that is empty or not an object is not a
/// confirmation.
pub(crate) fn body_confirm(body: &[u8]) -> bool {
    serde_json::from_slice::<Confirm>(body).is_ok_and(|parsed| parsed.confirm)
}

pub(crate) fn require_confirm(confirmed: bool, action: &str) -> Result<(), ApiFailure> {
    if confirmed {
        Ok(())
    } else {
        Err(ApiFailure::confirmation_required(action))
    }
}

/// An optional JSON body: empty means the defaults.
pub(crate) fn optional_json<T>(body: &Bytes) -> Result<T, ApiFailure>
where
    T: DeserializeOwned + Default,
{
    if body.iter().all(u8::is_ascii_whitespace) {
        return Ok(T::default());
    }
    serde_json::from_slice(body).map_err(|_| {
        ApiFailure::bad_request("the request body is not valid JSON for this endpoint")
    })
}

pub(crate) fn clip(text: &str, max_chars: usize) -> String {
    text.chars().take(max_chars).collect()
}

pub(crate) fn clean_reference(reference: &str) -> Result<String, ApiFailure> {
    let reference = reference.trim();
    if reference.is_empty()
        || reference.chars().count() > 512
        || reference.chars().any(char::is_control)
    {
        return Err(ApiFailure::bad_request(
            "the reference is empty, too long or has control characters",
        ));
    }
    Ok(reference.to_string())
}

pub(crate) fn clean_tags(tags: Vec<String>) -> Result<Vec<String>, ApiFailure> {
    let mut cleaned: Vec<String> = Vec::with_capacity(tags.len());
    for tag in tags {
        let tag = tag.trim().to_lowercase();
        if tag.is_empty() {
            continue;
        }
        let valid = tag.chars().count() <= MAX_TAG_CHARS
            && tag
                .chars()
                .all(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '.'));
        if !valid {
            return Err(ApiFailure::bad_request(
                "a tag is at most 40 letters, digits, `_`, `-` or `.`",
            ));
        }
        if !cleaned.contains(&tag) {
            cleaned.push(tag);
        }
    }
    if cleaned.len() > MAX_TAGS {
        return Err(ApiFailure::bad_request("at most 20 tags"));
    }
    Ok(cleaned)
}

pub(crate) fn clean_lang(lang: Option<String>) -> Result<Option<String>, ApiFailure> {
    let Some(lang) = lang else {
        return Ok(None);
    };
    let lang = lang.trim().to_ascii_lowercase();
    if lang.is_empty() {
        return Ok(None);
    }
    if lang.len() > 8 || !lang.chars().all(|c| c.is_ascii_alphabetic() || c == '-') {
        return Err(ApiFailure::bad_request(
            "lang_hint is a language code such as `ru`, `es` or `en`",
        ));
    }
    Ok(Some(lang))
}

pub(crate) fn clean_name(name: Option<String>) -> Result<Option<String>, ApiFailure> {
    let Some(name) = name else {
        return Ok(None);
    };
    let name = name.trim().to_string();
    if name.is_empty() {
        return Ok(None);
    }
    if name.chars().count() > MAX_NAME_CHARS || name.chars().any(char::is_control) {
        return Err(ApiFailure::bad_request(
            "the name is too long or has control characters",
        ));
    }
    Ok(Some(name))
}

/// The copy of a request body that goes to `audit_log`: invitation links reduced to a stub
/// and long strings clipped. Keys that may hold a secret are redacted by `server_db::audit`.
pub(crate) fn sanitize_for_audit(value: Value) -> Value {
    match value {
        Value::String(text) => Value::String(sanitize_text(&text)),
        Value::Array(items) => Value::Array(items.into_iter().map(sanitize_for_audit).collect()),
        Value::Object(map) => Value::Object(
            map.into_iter()
                .map(|(key, value)| (key, sanitize_for_audit(value)))
                .collect(),
        ),
        other => other,
    }
}

fn sanitize_text(text: &str) -> String {
    let lowered = text.to_ascii_lowercase();
    if lowered.contains("t.me/+") || lowered.contains("joinchat") {
        return "t.me/+…".to_string();
    }
    clip(text, MAX_AUDIT_STRING_CHARS)
}

#[cfg(test)]
mod tests;

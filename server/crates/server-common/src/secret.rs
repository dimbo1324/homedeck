//! Secrets come from Docker secrets (`/run/secrets/<name>`), never from `server.toml`.
//!
//! For a developer outside Docker the same name may be given as `<NAME>_FILE` (a path) or,
//! last, as `<NAME>` itself. The value never reaches a log: `Debug` and `Display` print a
//! placeholder.

use std::path::{Path, PathBuf};

use crate::error::{CommonError, Result};

const SECRETS_DIR: &str = "/run/secrets";

#[derive(Clone, PartialEq, Eq)]
pub struct SecretString(String);

impl SecretString {
    pub fn new(value: impl Into<String>) -> Self {
        Self(value.into())
    }

    /// The value itself, for the one place that sends it (a header, a login call).
    pub fn expose(&self) -> &str {
        &self.0
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl std::fmt::Debug for SecretString {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("SecretString(<redacted>)")
    }
}

impl std::fmt::Display for SecretString {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("<redacted>")
    }
}

/// Reads the secret `name` (lower case, as the compose file names it).
pub fn read_secret(name: &str) -> Result<SecretString> {
    read_optional_secret(name)?
        .ok_or_else(|| CommonError::MissingSecret(name.to_string(), env_name(name)))
}

/// Like [`read_secret`], but a secret that is not configured at all is `None`. A secret
/// that is configured and unreadable is still an error.
pub fn read_optional_secret(name: &str) -> Result<Option<SecretString>> {
    let docker = Path::new(SECRETS_DIR).join(name);
    if docker.is_file() {
        return read_file(&docker).map(Some);
    }
    let variable = env_name(name);
    if let Ok(path) = std::env::var(format!("{variable}_FILE")) {
        return read_file(&PathBuf::from(path)).map(Some);
    }
    match std::env::var(&variable) {
        Ok(value) if !value.trim().is_empty() => Ok(Some(SecretString::new(value.trim()))),
        _ => Ok(None),
    }
}

fn env_name(name: &str) -> String {
    name.to_ascii_uppercase().replace(['-', '.'], "_")
}

fn read_file(path: &Path) -> Result<SecretString> {
    let text = std::fs::read_to_string(path).map_err(|source| CommonError::ReadFile {
        path: path.to_path_buf(),
        source,
    })?;
    Ok(SecretString::new(text.trim()))
}

#[cfg(test)]
mod tests;

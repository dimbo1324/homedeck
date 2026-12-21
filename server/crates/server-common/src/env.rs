//! Where a service finds its data, its peers and its secrets: environment variables with
//! the defaults of the compose file, so a container needs almost none set by hand.

use std::net::SocketAddr;
use std::path::PathBuf;

use crate::error::{CommonError, Result};
use crate::secret::{SecretString, read_optional_secret, read_secret};

/// Secret names, as the compose file declares them.
pub mod secret_names {
    pub const PG_PASSWORD: &str = "pg_password";
    pub const NATS_PASSWORD: &str = "nats_password";
    pub const INTERNAL_TOKEN: &str = "internal_token";
    pub const MCP_TOKEN: &str = "mcp_token";
    pub const LITELLM_KEY: &str = "litellm_key";
    pub const TG_API_ID: &str = "tg_api_id";
    pub const TG_API_HASH: &str = "tg_api_hash";
    pub const BOT_TOKEN: &str = "bot_token";
}

/// The folders of `D:\homedeck-data` as a container sees them.
#[derive(Debug, Clone)]
pub struct DataPaths {
    /// The JSONL archive, written only by the collector.
    pub archive: PathBuf,
    /// `chats.toml`, `telegram.json`, `server.toml`, `interests.toml`.
    pub config: PathBuf,
    pub exports: PathBuf,
    pub backups: PathBuf,
    pub models: PathBuf,
    /// The Telegram session: a Docker volume of its own, never inside the data folder.
    pub session: PathBuf,
}

impl DataPaths {
    pub fn from_env() -> Self {
        Self {
            archive: path_var("HOMEDECK_ARCHIVE_DIR", "/data/archive"),
            config: path_var("HOMEDECK_CONFIG_DIR", "/data/config"),
            exports: path_var("HOMEDECK_EXPORTS_DIR", "/data/exports"),
            backups: path_var("HOMEDECK_BACKUPS_DIR", "/data/backups"),
            models: path_var("HOMEDECK_MODELS_DIR", "/data/models"),
            session: path_var("HOMEDECK_SESSION_DIR", "/data/session"),
        }
    }

    pub fn server_toml(&self) -> PathBuf {
        self.config.join("server.toml")
    }

    pub fn interests_toml(&self) -> PathBuf {
        self.config.join("interests.toml")
    }

    pub fn chats_toml(&self) -> PathBuf {
        self.config.join("chats.toml")
    }

    pub fn telegram_json(&self) -> PathBuf {
        self.config.join("telegram.json")
    }

    pub fn digests_dir(&self) -> PathBuf {
        self.exports.join("digests")
    }

    pub fn obsidian_dir(&self) -> PathBuf {
        self.exports.join("obsidian")
    }
}

#[derive(Debug, Clone)]
pub struct NatsEnv {
    pub url: String,
    pub user: Option<String>,
    pub password: Option<SecretString>,
}

#[derive(Debug, Clone)]
pub struct PostgresEnv {
    pub host: String,
    pub port: u16,
    pub user: String,
    pub database: String,
    pub password: SecretString,
    pub max_connections: u32,
}

impl PostgresEnv {
    /// The connection string. Holds the password: never log it.
    pub fn url(&self) -> SecretString {
        SecretString::new(format!(
            "postgres://{}:{}@{}:{}/{}",
            self.user,
            urlencode(self.password.expose()),
            self.host,
            self.port,
            self.database
        ))
    }
}

#[derive(Debug, Clone)]
pub struct ServiceEnv {
    /// The service's own name: the heartbeat key, the `source` of its events, the log field.
    pub service: String,
    pub paths: DataPaths,
    pub nats: NatsEnv,
    /// Where `/healthz` and `/readyz` (and, for the HTTP services, the API) listen.
    pub http_addr: SocketAddr,
    pub control_api_url: String,
    pub agent_url: String,
    pub litellm_url: String,
    pub valkey_url: String,
}

impl ServiceEnv {
    pub fn from_env(service: &str) -> Result<Self> {
        let http_addr = string_var("HOMEDECK_HTTP_ADDR", "0.0.0.0:8080")
            .parse()
            .map_err(|error: std::net::AddrParseError| {
                CommonError::BadEnv("HOMEDECK_HTTP_ADDR", error.to_string())
            })?;
        Ok(Self {
            service: service.to_string(),
            paths: DataPaths::from_env(),
            nats: NatsEnv {
                url: string_var("NATS_URL", "nats://nats:4222"),
                user: std::env::var("NATS_USER")
                    .ok()
                    .filter(|user| !user.is_empty()),
                password: read_optional_secret(secret_names::NATS_PASSWORD)?,
            },
            http_addr,
            control_api_url: string_var("CONTROL_API_URL", "http://control-api:8080"),
            agent_url: string_var("AGENT_URL", "http://agent:8080"),
            litellm_url: string_var("LITELLM_URL", "http://litellm:4000"),
            valkey_url: string_var("VALKEY_URL", "redis://valkey:6379"),
        })
    }

    /// Postgres settings. Only services on the `core` network call this; the linker has no
    /// database by design (spec §4.4).
    pub fn postgres(&self) -> Result<PostgresEnv> {
        let port =
            string_var("PGPORT", "5432")
                .parse()
                .map_err(|error: std::num::ParseIntError| {
                    CommonError::BadEnv("PGPORT", error.to_string())
                })?;
        let max_connections = string_var("PG_MAX_CONNECTIONS", "8").parse().map_err(
            |error: std::num::ParseIntError| {
                CommonError::BadEnv("PG_MAX_CONNECTIONS", error.to_string())
            },
        )?;
        Ok(PostgresEnv {
            host: string_var("PGHOST", "postgres"),
            port,
            user: string_var("PGUSER", "homedeck"),
            database: string_var("PGDATABASE", "homedeck"),
            password: read_secret(secret_names::PG_PASSWORD)?,
            max_connections,
        })
    }

    pub fn internal_token(&self) -> Result<SecretString> {
        read_secret(secret_names::INTERNAL_TOKEN)
    }

    pub fn litellm_key(&self) -> Result<SecretString> {
        read_secret(secret_names::LITELLM_KEY)
    }

    pub fn mcp_token(&self) -> Result<SecretString> {
        read_secret(secret_names::MCP_TOKEN)
    }
}

fn string_var(name: &str, default: &str) -> String {
    std::env::var(name)
        .ok()
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| default.to_string())
}

fn path_var(name: &str, default: &str) -> PathBuf {
    PathBuf::from(string_var(name, default))
}

/// Percent-encodes the characters a password may hold that a URL's userinfo may not.
fn urlencode(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                out.push(char::from(byte));
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

#[cfg(test)]
mod tests;

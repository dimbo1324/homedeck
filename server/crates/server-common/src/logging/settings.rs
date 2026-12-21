//! How much is logged, from `[logging]` of `server.toml`: wider by naming more areas, deeper
//! by raising a level. It is read again while the service runs, so neither needs a restart.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LogLevel {
    Off,
    Error,
    Warn,
    /// Each process once, when it ends.
    #[default]
    Info,
    /// The steps inside a process.
    Debug,
    /// Every item a step handles.
    Trace,
}

impl LogLevel {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Error => "error",
            Self::Warn => "warn",
            Self::Info => "info",
            Self::Debug => "debug",
            Self::Trace => "trace",
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct LoggingConfig {
    /// Every service, every area.
    pub level: LogLevel,
    /// Also a line when a process starts: what to turn on when one seems to hang.
    pub starts: bool,
    /// One service, every area of it.
    pub services: BTreeMap<String, LogLevel>,
    /// One area in every service: a name of [`AREAS`], or a module path.
    pub areas: BTreeMap<String, LogLevel>,
}

/// Names for the parts that several services share; anything else is taken as a module path.
pub const AREAS: &[(&str, &[&str])] = &[
    ("bus", &["server_common::bus"]),
    ("db", &["server_db", "sqlx"]),
    ("digest", &["server_digest"]),
    ("gpu", &["server_common::gpu_lock"]),
    ("http", &["server_common::http", "tower_http"]),
    ("llm", &["server_common::llm", "server_common::spending"]),
    ("privacy", &["server_common::privacy"]),
    (
        "search",
        &["server_tools::search", "server_tools::pg_query"],
    ),
    ("telegram", &["homedeck_telegram"]),
    ("tools", &["server_tools"]),
];

/// Libraries are quiet unless an area names them.
const LIBRARIES: &[&str] = &[
    "async_nats",
    "h2",
    "hyper",
    "hyper_util",
    "reqwest",
    "rustls",
    "sqlx",
    "tower",
    "tower_http",
];

impl LoggingConfig {
    /// The filter for one service, in `tracing`'s directive syntax.
    pub fn directives(&self, service: &str) -> String {
        let level = self.services.get(service).copied().unwrap_or(self.level);
        let mut out = vec![level.as_str().to_string()];
        let quiet = if level == LogLevel::Off {
            "off"
        } else {
            "warn"
        };
        out.extend(LIBRARIES.iter().map(|library| format!("{library}={quiet}")));
        for (area, level) in &self.areas {
            match AREAS.iter().find(|(name, _)| name == area) {
                Some((_, targets)) => {
                    out.extend(
                        targets
                            .iter()
                            .map(|target| format!("{target}={}", level.as_str())),
                    );
                }
                None if is_module_path(area) => out.push(format!("{area}={}", level.as_str())),
                None => {}
            }
        }
        out.join(",")
    }

    /// Area names that select nothing, for a warning.
    pub fn unknown_areas(&self) -> Vec<&str> {
        self.areas
            .keys()
            .map(String::as_str)
            .filter(|area| !AREAS.iter().any(|(name, _)| name == area) && !is_module_path(area))
            .collect()
    }
}

fn is_module_path(area: &str) -> bool {
    (area.contains("::") || area.contains('_'))
        && area
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b':')
}

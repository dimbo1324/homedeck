//! Logging (spec §7, observability; `server/docs/logging.md`): JSON lines on standard output,
//! one per finished process and one per notable event, in the same shape from every service,
//! Rust or Python (`contracts/logging/`).
//!
//! The rule inherited from homedeck: no message text, name, phone number, invitation hash or
//! token in a log line. Log identifiers (`chat_id`, `msg_id`, `sha256`, `url_hash`) as fields;
//! never format a payload into a message. [`guard`] is the safety net under that rule.
//!
//! How much is logged is `[logging]` of `server.toml`, applied while the service runs.

pub mod guard;
mod layer;
mod process;
mod settings;
pub mod trace_id;

use std::fmt::Display;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;
use tracing_subscriber::{EnvFilter, Registry, reload};

pub use layer::{JsonLayer, Sink, Stdout};
pub use process::{Outcome, note, observe, observe_sync, skipped};
pub use settings::{AREAS, LogLevel, LoggingConfig};

/// How often `server.toml` is looked at for a changed `[logging]` section.
const RELOAD_EVERY: Duration = Duration::from_secs(15);

/// Runs a service: logs from its first moment, follows the log settings while it works, and
/// says how it ended. This is the whole of a service's `main`.
pub async fn service<F, Run, E>(name: &str, run: Run) -> Result<(), E>
where
    Run: FnOnce() -> F,
    F: Future<Output = Result<(), E>>,
    E: Display,
{
    tokio::spawn(init(name).follow());
    let result = run().await;
    match &result {
        Ok(()) => tracing::info!("stopped"),
        Err(error) => tracing::error!(error = format!("{error:#}"), "stopped by an error"),
    }
    result
}

/// The installed logger: what [`Logging::follow`] adjusts.
struct Logging {
    service: String,
    server_toml: PathBuf,
    filter: reload::Handle<EnvFilter, Registry>,
    starts: Arc<AtomicBool>,
    applied: LoggingConfig,
    /// `RUST_LOG` is set: it wins, and the file is not followed.
    pinned: bool,
}

fn init(service: &str) -> Logging {
    let server_toml = crate::env::DataPaths::from_env().server_toml();
    let applied = read(&server_toml).unwrap_or_default();
    let pin = std::env::var("RUST_LOG")
        .ok()
        .filter(|value| !value.trim().is_empty());
    let directives = pin.clone().unwrap_or_else(|| applied.directives(service));
    let (filter, handle) = reload::Layer::new(EnvFilter::new(directives));
    let starts = Arc::new(AtomicBool::new(applied.starts));
    let registry = tracing_subscriber::registry().with(filter);
    if std::env::var("HOMEDECK_LOG_FORMAT").is_ok_and(|format| format == "plain") {
        registry
            .with(tracing_subscriber::fmt::layer().with_target(false))
            .init();
    } else {
        registry
            .with(JsonLayer::new(service, Arc::new(Stdout), starts.clone()))
            .init();
    }
    log_panics();
    tracing::info!(
        version = env!("CARGO_PKG_VERSION"),
        log_level = applied.level.as_str(),
        log_pinned = pin.is_some(),
        "starting"
    );
    warn_unknown(&applied);
    Logging {
        service: service.to_string(),
        server_toml,
        filter: handle,
        starts,
        applied,
        pinned: pin.is_some(),
    }
}

impl Logging {
    /// Applies a changed `[logging]` section for as long as the process lives. A file that
    /// does not parse changes nothing: the last good settings stay.
    async fn follow(mut self) {
        if self.pinned {
            return;
        }
        let mut ticker = tokio::time::interval(RELOAD_EVERY);
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            ticker.tick().await;
            self.refresh();
        }
    }

    fn refresh(&mut self) {
        let Some(wanted) = read(&self.server_toml) else {
            return;
        };
        if wanted == self.applied {
            return;
        }
        let filter = EnvFilter::new(wanted.directives(&self.service));
        if let Err(error) = self.filter.reload(filter) {
            tracing::warn!(%error, "the log settings could not be applied");
            return;
        }
        self.starts.store(wanted.starts, Ordering::Relaxed);
        tracing::info!(log_level = wanted.level.as_str(), "log settings applied");
        warn_unknown(&wanted);
        self.applied = wanted;
    }
}

/// Only `[logging]`: the rest of the file is the service's own business, and a mistake there
/// must not silence the log that would report it.
fn read(server_toml: &std::path::Path) -> Option<LoggingConfig> {
    #[derive(Default, serde::Deserialize)]
    #[serde(default)]
    struct Section {
        logging: LoggingConfig,
    }
    match std::fs::read_to_string(server_toml) {
        Ok(text) => toml::from_str::<Section>(&text)
            .ok()
            .map(|section| section.logging),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            Some(LoggingConfig::default())
        }
        Err(_) => None,
    }
}

fn warn_unknown(config: &LoggingConfig) {
    let unknown = config.unknown_areas();
    if !unknown.is_empty() {
        tracing::warn!(areas = unknown.join(", "), "unknown log areas are ignored");
    }
}

/// A panic as a log line: where it happened. What it says may quote data, so that is left out.
fn log_panics() {
    std::panic::set_hook(Box::new(|info| {
        let location = info.location().map(ToString::to_string).unwrap_or_default();
        tracing::error!(location, "panic");
    }));
}

#[cfg(test)]
mod tests;

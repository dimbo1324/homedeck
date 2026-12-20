//! JSON logs on stdout, read by Docker and Dozzle (spec §7, observability).
//!
//! The rule inherited from homedeck: no message text, name, phone number, invitation hash
//! or token in a log line. Log identifiers (`chat_id`, `msg_id`, `sha256`, `url_hash`) as
//! structured fields; never format a payload into a message.

use tracing_subscriber::EnvFilter;
use tracing_subscriber::fmt::format::FmtSpan;

/// Installs the global subscriber. `RUST_LOG` overrides the default level (`info`).
pub fn init(service: &str) {
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    let plain = std::env::var("HOMEDECK_LOG_FORMAT").is_ok_and(|format| format == "plain");
    if plain {
        tracing_subscriber::fmt().with_env_filter(filter).with_target(false).init();
    } else {
        tracing_subscriber::fmt()
            .json()
            .flatten_event(true)
            .with_current_span(false)
            .with_span_events(FmtSpan::NONE)
            .with_env_filter(filter)
            .init();
    }
    tracing::info!(service, version = env!("CARGO_PKG_VERSION"), "starting");
}

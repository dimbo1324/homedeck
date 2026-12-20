//! Valkey keys (spec §5.5), named in one place so that two services never disagree about
//! one entry. Values are JSON unless stated otherwise.

use std::time::Duration;

/// `emb:<model>:<sha256(normalised text)>`, 90 days. Written by the enricher.
pub fn embedding(model: &str, text_sha256: &str) -> String {
    format!("emb:{model}:{text_sha256}")
}
pub const EMBEDDING_TTL: Duration = Duration::from_secs(90 * 24 * 3600);

/// `search:<sha256(query + filters)>`, 60 seconds. Written by the agent.
pub fn search(request_sha256: &str) -> String {
    format!("search:{request_sha256}")
}

/// A pending confirmation of a dangerous action, 60 seconds (spec §6.12). Written by the bot.
pub fn confirmation(token: &str) -> String {
    format!("confirm:{token}")
}
pub const CONFIRMATION_TTL: Duration = Duration::from_secs(60);

/// The last collector status the control API saw, for `/status` while the collector is
/// silent. 1 hour.
pub const COLLECTOR_STATUS: &str = "collector:status";
pub const COLLECTOR_STATUS_TTL: Duration = Duration::from_secs(3600);

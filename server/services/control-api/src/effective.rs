//! The settings in force: `server.toml` with the `settings` table layered on top.

use server_common::config::DigestMode;
use server_db::settings::{self, keys};

use crate::state::AppState;

#[derive(Debug, Clone)]
pub(crate) struct Effective {
    pub(crate) digest_mode: DigestMode,
    pub(crate) auto_publish_after_hours: u32,
    pub(crate) default_target: String,
    pub(crate) relevance_threshold: f32,
}

pub(crate) async fn load(state: &AppState) -> server_db::Result<Effective> {
    let config = &state.config;
    Ok(Effective {
        digest_mode: settings::get(&state.pool, keys::DIGEST_MODE)
            .await?
            .unwrap_or(config.digest.mode),
        auto_publish_after_hours: settings::get(&state.pool, keys::DIGEST_AUTO_HOURS)
            .await?
            .unwrap_or(config.digest.auto_publish_after_hours),
        default_target: settings::get(&state.pool, keys::DIGEST_DEFAULT_TARGET)
            .await?
            .unwrap_or_else(|| config.digest.default_target.clone()),
        relevance_threshold: settings::get(&state.pool, keys::RELEVANCE_THRESHOLD)
            .await?
            .unwrap_or(config.relevance.threshold),
    })
}

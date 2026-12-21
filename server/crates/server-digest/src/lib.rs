//! Building and rewriting digests. See the README for the pipeline.

mod build;
mod compose;
mod compute;
mod context;
mod editorial;
mod error;
mod guard;
pub mod hot_source;
mod observed;
pub mod profile;
mod rewrite;
pub mod scope;
mod store;

use std::sync::Arc;

use server_common::bus::Bus;
use server_common::config::ServerConfig;
use server_common::llm::LlmClient;
use server_common::privacy::LocalOnlyLookup;
use sqlx::PgPool;

pub use build::build;
pub use error::DigestError;
pub use rewrite::rewrite;

pub struct DigestDeps {
    pub pool: PgPool,
    pub bus: Bus,
    pub llm: LlmClient,
    pub lookup: Arc<dyn LocalOnlyLookup>,
    pub config: ServerConfig,
    pub zone: jiff::tz::TimeZone,
    /// A local model is served. Without one, a `local_only` chat is left out of every digest.
    pub local_model: bool,
}

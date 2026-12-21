//! The indexer: archive in, Postgres and events out.

mod app;
mod batch;
mod config;
mod cursor;
mod directory;
mod engine;
mod enrich;
mod error;
mod events;
mod jobs;
mod parse;
mod parts;
mod prepare;
mod reconcile;
mod rows;
mod scan;
mod store;

pub(crate) const SERVICE: &str = "indexer";

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    server_common::logging::service(SERVICE, app::run).await
}

#[cfg(test)]
mod it;

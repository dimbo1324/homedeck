//! The HomeDeck Server control API: the one management API the bot, `hdctl` and MCP call.

mod auth;
mod backup;
mod chat_key;
mod cleanup;
mod collector;
mod confirm;
mod cron;
mod digests;
mod diskinfo;
mod docker;
mod effective;
mod failure;
mod input;
mod jobs;
mod library_sync;
mod markdown_export;
mod monitor;
mod pruning;
mod queues;
mod reports;
mod routes;
mod scheduler;
mod schedules;
mod secret_watch;
mod selfcheck;
mod spending;
mod startup;
mod state;
mod storage;
mod wake;

#[cfg(test)]
mod integration;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    server_common::logging::service(state::SERVICE, startup::run).await
}

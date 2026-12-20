//! The agent service: answers, MCP, the tools over HTTP, and the digest jobs.

mod agent;
mod app;
mod auth;
mod error;
mod http;
mod jobs;
mod mcp;
mod ready;

use server_common::config::ServerConfig;
use server_common::env::ServiceEnv;
use server_common::{shutdown, telemetry};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    telemetry::init(app::SERVICE);
    let env = ServiceEnv::from_env(app::SERVICE)?;
    let config = ServerConfig::load(&env.paths.server_toml())?;
    let cancel = shutdown::signal_token();
    app::run(env, config, cancel).await
}

#[cfg(test)]
mod test_support;

//! Starting the agent, in the order every service follows (`server/docs/conventions.md`):
//! environment, Postgres, bus, cache, model client, health and API server, heartbeat, the jobs
//! consumer; then wait for the shutdown token and give every task its grace period.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::Context;
use redis::aio::ConnectionManager;
use server_common::bus::{self, Bus};
use server_common::config::ServerConfig;
use server_common::env::{ServiceEnv, secret_names};
use server_common::health::{self, NatsReady, ReadinessCheck};
use server_common::llm::LlmClient;
use server_common::privacy::LocalOnlyLookup;
use server_common::secret::read_secret;
use server_common::spending::Spending;
use server_common::{heartbeat, shutdown};
use server_db::PgReady;
use server_db::chats::PgLocalOnly;
use server_db::failed_jobs::PgFailedJobs;
use server_db::heartbeat::PgHeartbeat;
use server_db::spending::PgSpending;
use server_digest::DigestDeps;
use server_tools::privacy::Aliases;
use server_tools::{ToolEnv, default_registry};
use tokio_util::sync::CancellationToken;

use crate::agent::Agent;
use crate::auth::Bearer;
use crate::http::ApiState;
use crate::jobs::{self, DigestJobs};
use crate::ready::LitellmReady;
use crate::{http, mcp};

pub(crate) const SERVICE: &str = "agent";
const LLM_TIMEOUT: Duration = Duration::from_secs(120);
const VALKEY_ATTEMPTS: u32 = 5;

async fn connect_valkey(url: &str) -> Option<ConnectionManager> {
    let client = match redis::Client::open(url) {
        Ok(client) => client,
        Err(error) => {
            tracing::warn!(%error, "the Valkey address is not valid; running without a cache");
            return None;
        }
    };
    for attempt in 1..=VALKEY_ATTEMPTS {
        match ConnectionManager::new(client.clone()).await {
            Ok(connection) => return Some(connection),
            Err(error) => {
                tracing::warn!(%error, attempt, "Valkey is not reachable");
                tokio::time::sleep(Duration::from_secs(2)).await;
            }
        }
    }
    tracing::warn!("running without a cache");
    None
}

pub(crate) async fn run(
    env: ServiceEnv,
    config: ServerConfig,
    cancel: CancellationToken,
) -> anyhow::Result<()> {
    let pool = server_db::connect(&env.postgres()?, SERVICE).await?;
    let bus = Bus::connect(&env.nats, SERVICE).await?;
    let valkey = connect_valkey(&env.valkey_url).await;
    let spending = Spending::new(
        config.spending.clone(),
        config.spending_zone(),
        Arc::new(PgSpending(pool.clone())),
    );
    let llm =
        LlmClient::new(&env.litellm_url, env.litellm_key()?, LLM_TIMEOUT)?.with_spending(spending);
    let lookup: Arc<dyn LocalOnlyLookup> = Arc::new(PgLocalOnly(pool.clone()));
    let zone = config.timezone();
    let internal = Bearer::new(env.internal_token()?);
    let mcp_token = Bearer::new(read_secret(secret_names::MCP_TOKEN).context("the MCP token")?);

    let tool_env = Arc::new(ToolEnv {
        pool: pool.clone(),
        bus: bus.clone(),
        valkey,
        llm: llm.clone(),
        lookup: lookup.clone(),
        config: config.clone(),
        zone: zone.clone(),
    });
    let registry = Arc::new(default_registry());
    let aliases = Arc::new(Mutex::new(Aliases::default()));
    let agent = Agent::new(
        tool_env.clone(),
        registry.clone(),
        cancel.clone(),
        server_common::machine::current().local_model,
    );

    let mut checks: Vec<Box<dyn ReadinessCheck>> = vec![
        Box::new(NatsReady(bus.client().clone())),
        Box::new(PgReady(pool.clone())),
    ];
    if std::env::var("HOMEDECK_AGENT_READY_REQUIRES_LLM").is_ok_and(|value| value == "1") {
        checks.push(Box::new(LitellmReady::new(&env.litellm_url)));
    }
    let router = health::router(checks)
        .merge(http::router(
            ApiState {
                agent,
                env: tool_env.clone(),
                registry: registry.clone(),
                aliases: aliases.clone(),
            },
            internal,
        ))
        .merge(mcp::router(
            tool_env,
            registry,
            aliases,
            mcp_token,
            &config.mcp,
        ));

    let server = tokio::spawn(health::serve(env.http_addr, router, cancel.clone()));

    let beat = PgHeartbeat {
        pool: pool.clone(),
        version: env!("CARGO_PKG_VERSION").to_string(),
    };
    let beats = {
        let cancel = cancel.clone();
        tokio::spawn(async move { heartbeat::run(&beat, SERVICE, cancel).await })
    };

    let digest_deps = Arc::new(DigestDeps {
        pool: pool.clone(),
        bus: bus.clone(),
        llm,
        lookup,
        config,
        zone,
        local_model: server_common::machine::current().local_model,
    });
    let consumer = {
        let cancel = cancel.clone();
        let bus = bus.clone();
        let handler = Arc::new(DigestJobs::new(digest_deps));
        let failed = Arc::new(PgFailedJobs(pool));
        tokio::spawn(
            async move { bus::run_consumer(&bus, jobs::spec(), handler, failed, cancel).await },
        )
    };

    let mut server = server;
    let mut server_ended = false;
    tokio::select! {
        () = cancel.cancelled() => {}
        ended = &mut server => {
            server_ended = true;
            tracing::error!(?ended, "the HTTP server stopped; shutting down");
            cancel.cancel();
        }
    }
    if !server_ended {
        shutdown::join_within_grace(server, SERVICE).await;
    }
    shutdown::join_within_grace(consumer, "jobs").await;
    shutdown::join_within_grace(beats, "heartbeat").await;
    Ok(())
}

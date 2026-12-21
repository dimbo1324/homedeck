//! Wiring, in the order of the service skeleton: telemetry, environment and `server.toml`,
//! Postgres (this service migrates), the bus (this service provisions the streams), the
//! schedules, the previous heartbeat, then the heartbeat itself and the work loops.

use std::collections::HashMap;
use std::sync::atomic::AtomicI64;
use std::time::{Duration, Instant};

use anyhow::Context;
use jiff::Timestamp;
use redis::aio::ConnectionManager;
use server_common::bus::Bus;
use server_common::config::ServerConfig;
use server_common::env::{PostgresEnv, ServiceEnv};
use server_common::heartbeat::{self as beat, SLEEP_GAP};
use server_common::{health, shutdown};
use server_db::PgPool;
use server_db::heartbeat::{self, PgHeartbeat};
use server_db::settings::{self, keys};
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use tokio::sync::{Mutex, RwLock};
use tokio_util::task::TaskTracker;

use crate::backup::PgTools;
use crate::cleanup::CleanupGate;
use crate::state::{AppState, DockerConfig, Inner, SERVICE};
use crate::storage::StorageGate;
use crate::{
    collector, digests, library_sync, monitor, reports, routes, scheduler, schedules, spending,
    storage,
};

const DEFAULT_LITELLM_DATABASE: &str = "litellm";
const DEFAULT_DOCKER_PROXY: &str = "http://docker-proxy:2375";
const DEFAULT_PROJECT: &str = "homedeck-server";

pub(crate) async fn run() -> anyhow::Result<()> {
    let env = ServiceEnv::from_env(SERVICE)?;
    let config = ServerConfig::load(&env.paths.server_toml())?;
    let zone = config.timezone();
    let specs = schedules::build_specs(&config)?;

    let postgres = env.postgres()?;
    let pool = server_db::connect(&postgres, SERVICE).await?;
    server_db::migrate(&pool).await?;
    let bus = Bus::connect(&env.nats, SERVICE).await?;
    bus.ensure_streams().await?;

    let token = env.internal_token()?;
    anyhow::ensure!(!token.is_empty(), "the internal token is empty");
    let cancel = shutdown::signal_token();
    let state = AppState::new(Inner {
        litellm: litellm_pool(&postgres)?,
        valkey: connect_valkey(&env.valkey_url).await,
        http: reqwest::Client::builder().build().context("HTTP client")?,
        docker: docker_config(),
        started: Instant::now(),
        collector: RwLock::new(None),
        library_seen: Mutex::new(None),
        down_alerted: Mutex::new(HashMap::new()),
        quiet_until: AtomicI64::new(0),
        backup_lock: Mutex::new(()),
        check_lock: Mutex::new(()),
        cleanup: CleanupGate::default(),
        storage: StorageGate::default(),
        pg_tools: PgTools::default(),
        tasks: TaskTracker::new(),
        cancel: cancel.clone(),
        pool: pool.clone(),
        bus,
        env,
        postgres,
        config,
        zone: zone.clone(),
        token,
    });

    schedules::seed(&pool, &specs, &state.config.owner.timezone, &zone).await?;
    if let Err(failure) = library_sync::ensure_rows(&state).await {
        tracing::warn!(reason = %failure, "library entries could not be reconciled at start");
    }

    let gap = startup_gap(&pool).await?;
    if let Err(error) = settings::set(&pool, keys::CONTROL_API_STARTED_AT, &Timestamp::now()).await
    {
        tracing::warn!(%error, "could not record the start time");
    }
    start_loops(&state, gap);

    let router = routes::router(state.clone());
    let served = health::serve(state.env.http_addr, router, cancel.clone()).await;
    cancel.cancel();
    state.tasks.close();
    if tokio::time::timeout(shutdown::GRACE, state.tasks.wait())
        .await
        .is_err()
    {
        tracing::warn!("background tasks did not stop within the grace period");
    }
    served.map_err(Into::into)
}

/// The downtime found at start: the newest heartbeat of any service is older than the sleep
/// gap. Read before this service's own heartbeat starts, which would hide it.
async fn startup_gap(pool: &PgPool) -> anyhow::Result<Option<Timestamp>> {
    let latest = heartbeat::latest(pool).await?;
    let now = Timestamp::now();
    Ok(latest.filter(|at| {
        u64::try_from(now.as_second() - at.as_second()).is_ok_and(|gap| gap > SLEEP_GAP.as_secs())
    }))
}

fn start_loops(state: &AppState, gap: Option<Timestamp>) {
    let sink = PgHeartbeat {
        pool: state.pool.clone(),
        version: env!("CARGO_PKG_VERSION").to_string(),
    };
    let cancel = state.cancel.clone();
    state
        .tasks
        .spawn(async move { beat::run(&sink, SERVICE, cancel).await });
    state
        .tasks
        .spawn(collector::run_status_listener(state.clone()));
    state.tasks.spawn(monitor::run_relay(state.clone()));
    state
        .tasks
        .spawn(monitor::run_service_monitor(state.clone()));
    state
        .tasks
        .spawn(digests::auto::run_draft_consumer(state.clone()));
    state
        .tasks
        .spawn(digests::auto::run_publish_loop(state.clone()));
    state.tasks.spawn(scheduler::run(state.clone(), gap));
    state.tasks.spawn(reports::disk_watch::run(state.clone()));
    state.tasks.spawn(storage::watch::run(state.clone()));
    state.tasks.spawn(spending::watch::run(state.clone()));
}

fn litellm_pool(postgres: &PostgresEnv) -> anyhow::Result<PgPool> {
    let database = std::env::var("LITELLM_DATABASE")
        .ok()
        .filter(|name| !name.trim().is_empty())
        .unwrap_or_else(|| DEFAULT_LITELLM_DATABASE.to_string());
    let mut target = postgres.clone();
    target.database = database;
    let options: PgConnectOptions = target
        .url()
        .expose()
        .parse()
        .context("LiteLLM database address")?;
    Ok(PgPoolOptions::new()
        .max_connections(2)
        .acquire_timeout(Duration::from_secs(5))
        .connect_lazy_with(options.application_name(SERVICE)))
}

async fn connect_valkey(url: &str) -> Option<ConnectionManager> {
    let client = redis::Client::open(url)
        .inspect_err(|error| tracing::warn!(%error, "the Valkey address is not valid; running without the cache"))
        .ok()?;
    match tokio::time::timeout(Duration::from_secs(10), ConnectionManager::new(client)).await {
        Ok(Ok(manager)) => Some(manager),
        Ok(Err(error)) => {
            tracing::warn!(%error, "Valkey is not reachable; running without the cache");
            None
        }
        Err(_) => {
            tracing::warn!("Valkey did not answer in time; running without the cache");
            None
        }
    }
}

fn docker_config() -> DockerConfig {
    let non_empty = |name: &str, default: &str| {
        std::env::var(name)
            .ok()
            .filter(|value| !value.trim().is_empty())
            .unwrap_or_else(|| default.to_string())
    };
    DockerConfig {
        enabled: std::env::var("DOCKER_PROXY_URL").map_or(true, |value| !value.trim().is_empty()),
        base_url: non_empty("DOCKER_PROXY_URL", DEFAULT_DOCKER_PROXY)
            .trim_end_matches('/')
            .to_string(),
        project: non_empty("COMPOSE_PROJECT_NAME", DEFAULT_PROJECT),
    }
}

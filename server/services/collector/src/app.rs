//! Wiring, in the service skeleton's order: environment, Postgres, bus, health, heartbeat,
//! then the work loops; on shutdown the facade is stopped within the grace period.

use std::sync::Arc;

use anyhow::Context;
use server_common::bus::Bus;
use server_common::env::ServiceEnv;
use server_common::health::{self, NatsReady};
use server_common::heartbeat;
use server_common::shutdown::{self, join_within_grace};
use server_db::PgReady;
use server_db::heartbeat::PgHeartbeat;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use crate::SERVICE;
use crate::alerts::Alerts;
use crate::commands::CommandServer;
use crate::events;
use crate::host::Host;
use crate::status::{CollectorReady, StatusCache, publish_final, run_publisher};

pub(crate) async fn run() -> anyhow::Result<()> {
    let env = ServiceEnv::from_env(SERVICE).context("environment")?;
    let cancel = shutdown::signal_token();

    let pool = server_db::connect(&env.postgres().context("postgres settings")?, SERVICE)
        .await
        .context("postgres")?;
    let bus = Bus::connect(&env.nats, SERVICE).await.context("nats")?;

    let cache = Arc::new(StatusCache::new());
    let alerts = Arc::new(Alerts::new(bus.clone()));
    let (event_sender, event_receiver) = mpsc::unbounded_channel();
    let host = Arc::new(Host::new(env.clone(), Arc::clone(&cache), event_sender));
    let events_done = CancellationToken::new();

    let router = health::router(vec![
        Box::new(NatsReady(bus.client().clone())),
        Box::new(PgReady(pool.clone())),
        Box::new(CollectorReady(Arc::clone(&cache))),
    ]);
    let health_task = tokio::spawn(health::serve(env.http_addr, router, cancel.clone()));

    let beat = Arc::new(PgHeartbeat {
        pool: pool.clone(),
        version: env!("CARGO_PKG_VERSION").to_string(),
    });
    let heartbeat_task = tokio::spawn({
        let cancel = cancel.clone();
        async move { heartbeat::run(beat.as_ref(), SERVICE, cancel).await }
    });

    let events_task = tokio::spawn(events::run(
        event_receiver,
        Arc::clone(&cache),
        alerts,
        events_done.clone(),
    ));
    let publisher_task = tokio::spawn(run_publisher(
        bus.clone(),
        Arc::clone(&cache),
        cancel.clone(),
    ));
    let host_task = tokio::spawn(Arc::clone(&host).run(cancel.clone()));
    let commands = Arc::new(CommandServer::new(
        bus.clone(),
        Arc::clone(&host),
        Arc::clone(&cache),
    ));
    let commands_task = tokio::spawn({
        let cancel = cancel.clone();
        async move { commands.run(cancel).await }
    });

    tracing::info!("collector ready");
    cancel.cancelled().await;

    join_within_grace(host_task, "facade").await;
    events_done.cancel();
    join_within_grace(events_task, "events").await;
    join_within_grace(commands_task, "commands").await;
    join_within_grace(publisher_task, "status publisher").await;
    join_within_grace(heartbeat_task, "heartbeat").await;
    publish_final(&bus, &cache).await;
    join_within_grace(health_task, "health").await;
    tracing::info!("collector stopped");
    Ok(())
}

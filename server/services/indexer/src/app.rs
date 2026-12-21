//! Wiring, in the service skeleton's order: environment, Postgres, bus, health, heartbeat,
//! then the indexing loop and the two consumers; on shutdown the current batch finishes.

use std::sync::Arc;

use anyhow::Context;
use server_common::bus::Bus;
use server_common::bus::{ConsumerSpec, run_consumer};
use server_common::config::ServerConfig;
use server_common::env::ServiceEnv;
use server_common::health::{self, NatsReady};
use server_common::shutdown::{self, join_within_grace};
use server_common::{heartbeat, subjects};
use server_db::PgReady;
use server_db::failed_jobs::PgFailedJobs;
use server_db::heartbeat::PgHeartbeat;
use std::time::Duration;

use crate::SERVICE;
use crate::config::Config;
use crate::engine::Engine;
use crate::enrich::EnrichHandler;
use crate::jobs::JobsHandler;
use crate::parts::Site;

const ENRICH_CONCURRENCY: usize = 4;
const JOBS_ACK_WAIT: Duration = Duration::from_secs(30 * 60);

pub(crate) async fn run() -> anyhow::Result<()> {
    let env = ServiceEnv::from_env(SERVICE).context("environment")?;
    let config = Config::from_env().context("indexer configuration")?;
    let link_ttl_days = ServerConfig::load(&env.paths.server_toml())
        .context("server.toml")?
        .retention
        .link_pages_days;
    let cancel = shutdown::signal_token();

    let pool = server_db::connect(&env.postgres().context("postgres settings")?, SERVICE)
        .await
        .context("postgres")?;
    let bus = Bus::connect(&env.nats, SERVICE).await.context("nats")?;

    let router = health::router(vec![
        Box::new(NatsReady(bus.client().clone())),
        Box::new(PgReady(pool.clone())),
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

    let engine = Arc::new(Engine::new(
        pool.clone(),
        bus.clone(),
        config,
        Site::from_env(env.paths.clone()),
    ));
    let engine_task = tokio::spawn(Arc::clone(&engine).run(cancel.clone()));

    let failed = Arc::new(PgFailedJobs(pool.clone()));
    let enrich_task = tokio::spawn({
        let (bus, failed, cancel) = (bus.clone(), failed.clone(), cancel.clone());
        let handler = Arc::new(EnrichHandler::new(pool.clone()).with_link_ttl_days(link_ttl_days));
        async move {
            let spec = ConsumerSpec::new(
                subjects::STREAM_ENRICH.name,
                subjects::consumers::INDEXER_ENRICH,
                &[
                    subjects::ENRICH_TRANSCRIPT,
                    subjects::ENRICH_OCR,
                    subjects::ENRICH_VISION,
                    subjects::ENRICH_DOCUMENT,
                    subjects::ENRICH_LINK,
                ],
            )
            .concurrency(ENRICH_CONCURRENCY);
            run_consumer(&bus, spec, handler, failed, cancel).await
        }
    });
    let jobs_task = tokio::spawn({
        let (bus, failed, cancel) = (bus.clone(), failed.clone(), cancel.clone());
        let handler = Arc::new(JobsHandler::new(Arc::clone(&engine)));
        async move {
            let spec = ConsumerSpec::new(
                subjects::STREAM_JOBS.name,
                subjects::consumers::INDEXER_JOBS,
                &[subjects::JOB_REINDEX, subjects::JOB_RECONCILE],
            )
            .ack_wait(JOBS_ACK_WAIT);
            run_consumer(&bus, spec, handler, failed, cancel).await
        }
    });

    tracing::info!("indexer ready");
    cancel.cancelled().await;

    join_within_grace(engine_task, "indexing loop").await;
    join_within_grace(enrich_task, "enrich consumer").await;
    join_within_grace(jobs_task, "jobs consumer").await;
    join_within_grace(heartbeat_task, "heartbeat").await;
    join_within_grace(health_task, "health").await;
    Ok(())
}

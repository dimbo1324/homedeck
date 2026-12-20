use std::sync::Arc;

use anyhow::Context;
use server_common::bus::{Bus, ConsumerSpec, FailedJobSink, Handler, run_consumer};
use server_common::config::ServerConfig;
use server_common::env::ServiceEnv;
use server_common::health::{self, NatsReady, ReadinessCheck};
use server_common::subjects::{self, consumers};
use server_common::{heartbeat, shutdown};
use server_db::PgReady;
use server_db::failed_jobs::PgFailedJobs;
use server_db::heartbeat::PgHeartbeat;
use tokio_util::sync::CancellationToken;

use crate::counters::Counters;
use crate::flush::Flusher;
use crate::jobs::{JOBS_ACK_WAIT, JobsHandler};
use crate::msg_handler::MsgHandler;

pub const SERVICE: &str = "analytics";
const MSG_CONCURRENCY: usize = 4;

pub async fn run() -> anyhow::Result<()> {
    let env = ServiceEnv::from_env(SERVICE)?;
    let config = ServerConfig::load(&env.paths.server_toml())?;
    let pool = server_db::connect(&env.postgres()?, SERVICE).await?;
    let bus = Bus::connect(&env.nats, SERVICE).await?;
    let cancel = shutdown::signal_token();

    let counters = Arc::new(Counters::default());
    let flusher = Arc::new(Flusher::new(pool.clone(), counters.clone()));
    let failed: Arc<dyn FailedJobSink> = Arc::new(PgFailedJobs(pool.clone()));

    let checks: Vec<Box<dyn ReadinessCheck>> = vec![
        Box::new(PgReady(pool.clone())),
        Box::new(NatsReady(bus.client().clone())),
    ];
    let health_task = tokio::spawn({
        let (addr, cancel) = (env.http_addr, cancel.clone());
        async move {
            if let Err(error) = health::serve(addr, health::router(checks), cancel).await {
                tracing::error!(%error, "health server stopped");
            }
        }
    });
    let heartbeat_task = tokio::spawn({
        let sink = PgHeartbeat {
            pool: pool.clone(),
            version: env!("CARGO_PKG_VERSION").to_string(),
        };
        let cancel = cancel.clone();
        async move { heartbeat::run(&sink, SERVICE, cancel).await }
    });
    let flush_task = tokio::spawn(flusher.clone().run(cancel.clone()));

    let msg_handler: Arc<dyn Handler> =
        Arc::new(MsgHandler::new(pool.clone(), counters, flusher.clone()));
    let msg_spec = ConsumerSpec::new(
        subjects::STREAM_MSG.name,
        consumers::ANALYTICS_MSG,
        &["msg.>"],
    )
    .concurrency(MSG_CONCURRENCY);
    let msg_task = spawn_consumer(&bus, msg_spec, msg_handler, failed.clone(), &cancel);

    let jobs_handler: Arc<dyn Handler> = Arc::new(JobsHandler::new(
        pool.clone(),
        config.hot.clone(),
        cancel.clone(),
    ));
    let jobs_spec = ConsumerSpec::new(
        subjects::STREAM_JOBS.name,
        consumers::ANALYTICS_JOBS,
        &[subjects::JOB_ROLLUPS, subjects::JOB_HOT],
    )
    .ack_wait(JOBS_ACK_WAIT);
    let jobs_task = spawn_consumer(&bus, jobs_spec, jobs_handler, failed, &cancel);

    cancel.cancelled().await;
    shutdown::join_within_grace(msg_task, "msg-consumer").await;
    shutdown::join_within_grace(jobs_task, "jobs-consumer").await;
    shutdown::join_within_grace(flush_task, "flusher").await;
    flusher
        .flush()
        .await
        .context("the final counter flush failed")?;
    shutdown::join_within_grace(heartbeat_task, "heartbeat").await;
    shutdown::join_within_grace(health_task, "health").await;
    Ok(())
}

fn spawn_consumer(
    bus: &Bus,
    spec: ConsumerSpec,
    handler: Arc<dyn Handler>,
    failed: Arc<dyn FailedJobSink>,
    cancel: &CancellationToken,
) -> tokio::task::JoinHandle<()> {
    let (bus, cancel) = (bus.clone(), cancel.clone());
    tokio::spawn(async move {
        let durable = spec.durable;
        if let Err(error) = run_consumer(&bus, spec, handler, failed, cancel.clone()).await {
            tracing::error!(consumer = durable, %error, "consumer failed; stopping the service");
            cancel.cancel();
        }
    })
}

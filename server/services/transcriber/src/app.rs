//! Wiring: environment, Postgres, bus, health, heartbeat, then the MEDIA consumer, the night
//! loop and the loop that takes up recordings waiting for a storage part. On shutdown the
//! engine child is killed through the cancellation token.

use std::sync::Arc;
use std::time::Duration;

use anyhow::Context;
use server_common::bus::{Bus, ConsumerSpec, run_consumer};
use server_common::env::ServiceEnv;
use server_common::health::{self, NatsReady};
use server_common::shutdown::{self, join_within_grace};
use server_common::storage::parts_root_from_env;
use server_common::{heartbeat, subjects};
use server_db::PgReady;
use server_db::failed_jobs::PgFailedJobs;
use server_db::heartbeat::PgHeartbeat;

use crate::SERVICE;
use crate::config::EngineConfig;
use crate::handler::MediaHandler;
use crate::night;
use crate::ready::ToolsReady;
use crate::waiting;
use crate::worker::Worker;

/// Longer than a keep-alive tick several times over: a missed tick must not redeliver a job
/// that is still running on the GPU.
const ACK_WAIT: Duration = Duration::from_secs(5 * 60);

pub(crate) async fn run() -> anyhow::Result<()> {
    let env = ServiceEnv::from_env(SERVICE).context("environment")?;
    let engine = EngineConfig::from_env(&env.paths.models).context("engine configuration")?;
    let machine = server_common::machine::current();
    tracing::info!(
        threads = engine.threads,
        general_model = %engine.general_model,
        cpus = machine.cpus,
        gpu_memory_mb = machine.gpu_memory_mb(),
        "engine configured"
    );
    let cancel = shutdown::signal_token();

    let pool = server_db::connect(&env.postgres().context("postgres settings")?, SERVICE)
        .await
        .context("postgres")?;
    let bus = Bus::connect(&env.nats, SERVICE).await.context("nats")?;

    let router = health::router(vec![
        Box::new(NatsReady(bus.client().clone())),
        Box::new(PgReady(pool.clone())),
        Box::new(ToolsReady {
            name: "crispasr",
            path: engine.crispasr.clone(),
        }),
        Box::new(ToolsReady {
            name: "ffmpeg",
            path: engine.ffmpeg.clone(),
        }),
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

    let worker = Arc::new(Worker {
        pool: pool.clone(),
        bus: bus.clone(),
        engine,
        paths: env.paths.clone(),
        parts_root: parts_root_from_env(),
        server_toml: env.paths.server_toml(),
        cancel: cancel.clone(),
    });

    let night_task = tokio::spawn(night::run(Arc::clone(&worker), cancel.clone()));
    let waiting_task = tokio::spawn(waiting::run(Arc::clone(&worker), cancel.clone()));
    let consumer_task = tokio::spawn({
        let (bus, cancel) = (bus.clone(), cancel.clone());
        let handler = Arc::new(MediaHandler::new(Arc::clone(&worker)));
        let failed = Arc::new(PgFailedJobs(pool.clone()));
        async move {
            let spec = ConsumerSpec::new(
                subjects::STREAM_MEDIA.name,
                subjects::consumers::TRANSCRIBER,
                &[
                    subjects::MEDIA_VOICE,
                    subjects::MEDIA_VIDEO_NOTE,
                    subjects::MEDIA_AUDIO,
                ],
            )
            .concurrency(1)
            .ack_wait(ACK_WAIT);
            run_consumer(&bus, spec, handler, failed, cancel).await
        }
    });

    tracing::info!("transcriber ready");
    cancel.cancelled().await;

    join_within_grace(consumer_task, "media consumer").await;
    join_within_grace(night_task, "night loop").await;
    join_within_grace(waiting_task, "part wait loop").await;
    join_within_grace(heartbeat_task, "heartbeat").await;
    join_within_grace(health_task, "health").await;
    Ok(())
}

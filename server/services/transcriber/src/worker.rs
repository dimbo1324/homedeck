//! One recording from job to transcript (spec §6.4).
//!
//! Order matters for the GPU: everything that waits (the database, ffmpeg) happens before
//! the lock is taken, and the lock is released the moment the engine has exited.

use std::path::PathBuf;
use std::sync::Arc;

use jiff::Timestamp;
use server_common::bus::Bus;
use server_common::config::ServerConfig;
use server_common::env::DataPaths;
use server_common::events::{EnrichDone, Envelope, MediaJob, MediaRef};
use server_common::logging::{note, observe, skipped};
use server_common::storage::{PART_OFFLINE_REASON, Storage, StorageError};
use server_common::{gpu_lock, ids, process, time};
use server_db::PgPool;
use tokio_util::sync::CancellationToken;

use crate::config::EngineConfig;
use crate::engine::{self, EngineError};
use crate::media::{self, MediaError, WorkDir};
use crate::models;
use crate::store;

/// A failure that repeats from this many deliveries on is final.
const ENGINE_ATTEMPTS: i64 = 3;
const GPU_HOLDER: &str = "transcriber";

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Done {
    Transcribed,
    /// The transcript of an identical file was reused; no GPU work.
    Reused,
    /// Too long for the daytime: waits for the night window.
    Deferred,
    /// The file is in a storage part that is not online: waits, as `deferred` with the reason
    /// `part_offline`, until the part is back. Never failed.
    WaitingForPart,
}

#[derive(Debug, thiserror::Error)]
pub(crate) enum JobError {
    /// May succeed later (the GPU wait was cancelled, the database is away).
    #[error("{0}")]
    Retry(String),
    /// Never will; the message is already marked failed.
    #[error("{0}")]
    Fatal(String),
}

fn retry(error: impl std::fmt::Display) -> JobError {
    JobError::Retry(error.to_string())
}

pub(crate) struct Worker {
    pub(crate) pool: PgPool,
    pub(crate) bus: Bus,
    pub(crate) engine: EngineConfig,
    pub(crate) paths: DataPaths,
    /// Where the parts after the first are mounted (`HOMEDECK_PARTS_DIR`).
    pub(crate) parts_root: PathBuf,
    pub(crate) server_toml: PathBuf,
    pub(crate) cancel: CancellationToken,
}

async fn observed<F>(job: &MediaJob, night: bool, work: F) -> Result<Done, JobError>
where
    F: std::future::Future<Output = Result<Done, JobError>>,
{
    let span = process!(
        "transcriber.job",
        chat_id = job.chat_id,
        msg_id = job.msg_id,
        sha256 = %job.sha256,
        night
    );
    observe(span, async {
        let done = work.await?;
        match done {
            Done::Transcribed => {}
            Done::Reused => note("reused", true),
            Done::Deferred => {
                note("deferred", true);
                skipped();
            }
            Done::WaitingForPart => {
                note("waiting", PART_OFFLINE_REASON);
                skipped();
            }
        }
        Ok(done)
    })
    .await
}

fn media_ref(job: &MediaJob) -> MediaRef {
    MediaRef {
        chat_id: job.chat_id,
        msg_id: job.msg_id,
        date: job.date,
        sha256: job.sha256.clone(),
        media_type: job.media_type,
    }
}

impl Worker {
    /// The registry as it is now. One that cannot be read is no reason to fail a recording:
    /// callers retry.
    pub(crate) fn storage(&self) -> Result<Storage, StorageError> {
        Storage::load_with(&self.paths, self.parts_root.clone())
    }

    pub(crate) fn server_config(&self) -> ServerConfig {
        ServerConfig::load(&self.server_toml).unwrap_or_else(|error| {
            tracing::warn!(%error, "server.toml could not be read; using the defaults");
            ServerConfig::default()
        })
    }

    pub(crate) fn in_night_window(&self, config: &ServerConfig) -> bool {
        in_window_at(Timestamp::now(), config)
    }

    async fn publish(&self, job: &MediaJob, event: EnrichDone) -> Result<(), JobError> {
        let subject = event.subject();
        let envelope = Envelope::with_id(
            ids::message_event_id(subject, job.chat_id, job.msg_id, 0),
            subject,
            self.bus.source(),
            event,
        );
        self.bus.publish(subject, &envelope).await.map_err(retry)
    }

    async fn publish_done(
        &self,
        job: &MediaJob,
        model: &str,
        lang: Option<String>,
        text: &str,
    ) -> Result<(), JobError> {
        self.publish(
            job,
            EnrichDone::Transcript {
                media: media_ref(job),
                model: model.to_string(),
                lang,
                chars: text.chars().count(),
            },
        )
        .await
    }

    /// Records a final failure: the row, the event, and the error for the consumer.
    async fn fail(&self, job: &MediaJob, reason: String) -> JobError {
        if let Err(error) = store::mark_failed(&self.pool, job, &reason).await {
            tracing::warn!(chat_id = job.chat_id, msg_id = job.msg_id, %error, "could not mark a recording failed");
        }
        let event = EnrichDone::Failed {
            stage: "transcribe".to_string(),
            media: Some(media_ref(job)),
            url_hash: None,
            error: reason.clone(),
        };
        if let Err(error) = self.publish(job, event).await {
            tracing::warn!(chat_id = job.chat_id, msg_id = job.msg_id, %error, "could not publish a failure");
        }
        JobError::Fatal(reason)
    }

    /// Runs one job. `night` skips the daytime length rule (the night loop's own jobs).
    /// `attempt` is the delivery count; an engine failure on the last attempts is final.
    pub(crate) async fn run_job(
        self: &Arc<Self>,
        job: &MediaJob,
        attempt: i64,
        night: bool,
    ) -> Result<Done, JobError> {
        observed(job, night, self.run_unobserved(job, attempt, night)).await
    }

    async fn run_unobserved(
        &self,
        job: &MediaJob,
        attempt: i64,
        night: bool,
    ) -> Result<Done, JobError> {
        if let Some(blob) = store::blob(&self.pool, &job.sha256).await.map_err(retry)? {
            store::finish(
                &self.pool,
                job,
                &blob.text,
                blob.lang.as_deref(),
                &blob.model,
                false,
            )
            .await
            .map_err(retry)?;
            self.publish_done(job, &blob.model, blob.lang, &blob.text)
                .await?;
            return Ok(Done::Reused);
        }

        let storage = self.storage().map_err(retry)?;
        let source = match media::resolve(&storage, &job.file_path) {
            Ok(path) => path,
            Err(MediaError::PartOffline(number)) => {
                store::mark_waiting(&self.pool, job).await.map_err(retry)?;
                note("part", number);
                return Ok(Done::WaitingForPart);
            }
            Err(error) => return Err(self.fail(job, error.to_string()).await),
        };
        let duration = match job.duration_s.filter(|seconds| *seconds > 0.0) {
            Some(seconds) => Some(seconds),
            None => media::probe_duration(&self.engine, &source).await,
        };

        if !night {
            let config = self.server_config();
            if should_defer(
                duration,
                config.gpu.voice_max_minutes_daytime,
                self.in_night_window(&config),
            ) {
                store::mark_deferred(&self.pool, job, duration)
                    .await
                    .map_err(retry)?;
                return Ok(Done::Deferred);
            }
        }

        let hint = match job.lang_hint.clone() {
            Some(hint) => Some(hint),
            None => store::lang_hint(&self.pool, job.chat_id)
                .await
                .map_err(retry)?,
        };
        let choice = models::choose(hint.as_deref(), &self.engine);
        note("model", choice.model_name());
        let model_path = choice.path(&self.engine);
        if !model_path.is_file() {
            let reason = format!("the model file {} is missing", model_path.display());
            return Err(self.fail(job, reason).await);
        }

        let work = WorkDir::create(&self.engine.temp_dir)
            .await
            .map_err(retry)?;
        let wav = work.path().join("audio.wav");
        let convert = observe(process!(debug, "transcriber.convert"), async {
            media::to_wav(&self.engine, &source, &wav, &self.cancel).await
        })
        .await;
        match convert {
            Ok(()) => {}
            Err(MediaError::Cancelled) => return Err(retry("cancelled")),
            Err(error) => return Err(self.fail(job, error.to_string()).await),
        }

        let guard = gpu_lock::acquire(&self.bus, GPU_HOLDER, &self.cancel)
            .await
            .map_err(retry)?;
        let outcome = observe(
            process!(debug, "transcriber.engine"),
            engine::transcribe(
                &self.engine,
                &choice,
                &wav,
                work.path(),
                duration,
                &self.cancel,
            ),
        )
        .await;
        guard.release().await;

        let transcript = match outcome {
            Ok(transcript) => transcript,
            Err(EngineError::Cancelled) => return Err(retry("cancelled")),
            Err(error) if engine_failure_is_final(attempt) => {
                return Err(self.fail(job, error.to_string()).await);
            }
            Err(error) => return Err(retry(error)),
        };

        let lang = transcript
            .lang
            .clone()
            .or_else(|| (choice.language != "auto").then(|| choice.language.clone()));
        let model = choice.model_name();
        store::finish(
            &self.pool,
            job,
            &transcript.text,
            lang.as_deref(),
            &model,
            true,
        )
        .await
        .map_err(retry)?;
        self.publish_done(job, &model, lang, &transcript.text)
            .await?;
        note("chars", transcript.text.chars().count());
        Ok(Done::Transcribed)
    }
}

/// Whether `at` falls in the owner's night window (`gpu.night_window` in the owner's zone).
pub(crate) fn in_window_at(at: Timestamp, config: &ServerConfig) -> bool {
    time::in_daily_window(at, &config.gpu.night_window, &config.timezone())
}

/// A recording longer than the daytime limit waits for the night; a length nobody knows is
/// treated as short.
pub(crate) fn should_defer(duration_secs: Option<f64>, max_minutes: u32, in_night: bool) -> bool {
    let limit = f64::from(max_minutes) * 60.0;
    !in_night && duration_secs.is_some_and(|seconds| seconds > limit)
}

/// An engine failure on this delivery or a later one is not retried.
pub(crate) fn engine_failure_is_final(attempt: i64) -> bool {
    attempt >= ENGINE_ATTEMPTS
}

#[cfg(test)]
mod tests;

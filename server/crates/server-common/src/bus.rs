//! NATS JetStream: publishing with idempotency keys, request-reply, and the durable
//! consumer loop every worker runs (spec §4.2.3, §5.4).
//!
//! The consumer loop holds the delivery rules in one place:
//! - a message is acknowledged only after its handler finished writing (ack after write);
//! - a retryable failure is NAKed with a growing delay from [`subjects::BACKOFF`];
//! - the fifth failure, or a failure the handler calls fatal, goes to `failed_jobs`
//!   through [`FailedJobSink`], raises `evt.alert.warning`, and is terminated;
//! - on shutdown the loop finishes the message in hand and stops taking new ones.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use async_nats::jetstream::{self, AckKind, consumer::PullConsumer};
use async_nats::{HeaderMap, jetstream::consumer::pull};
use async_trait::async_trait;
use bytes::Bytes;
use futures::StreamExt;
use serde::Serialize;
use serde::de::DeserializeOwned;
use tokio_util::sync::CancellationToken;

use crate::env::NatsEnv;
use crate::error::{CommonError, Result};
use crate::events::{Alert, AlertLevel, Envelope};
use crate::logging::{observe, trace_id};
use crate::process;
use crate::subjects::{self, StreamSpec};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const PUBLISH_ACK_TIMEOUT: Duration = Duration::from_secs(10);
/// How often a busy consumer says what it got through. Single messages are logged one level
/// deeper (`bus = "debug"`): a first download brings hundreds of thousands.
const SUMMARY_EVERY: Duration = Duration::from_secs(60);

#[derive(Clone)]
pub struct Bus {
    client: async_nats::Client,
    js: jetstream::Context,
    source: String,
}

impl Bus {
    /// Connects, retrying the first connection: at boot NATS may come up after the service.
    pub async fn connect(nats: &NatsEnv, service: &str) -> Result<Self> {
        let mut options = async_nats::ConnectOptions::new()
            .name(service)
            .connection_timeout(CONNECT_TIMEOUT)
            .retry_on_initial_connect();
        if let (Some(user), Some(password)) = (&nats.user, &nats.password) {
            options = options.user_and_password(user.clone(), password.expose().to_string());
        }
        let client = options.connect(&nats.url).await.map_err(CommonError::bus)?;
        let js = jetstream::new(client.clone());
        tracing::info!(url = %nats.url, "connected to NATS");
        Ok(Self {
            client,
            js,
            source: service.to_string(),
        })
    }

    pub fn client(&self) -> &async_nats::Client {
        &self.client
    }

    pub fn jetstream(&self) -> &jetstream::Context {
        &self.js
    }

    pub fn source(&self) -> &str {
        &self.source
    }

    /// Creates every stream of [`subjects::ALL_STREAMS`] that does not exist and the locks
    /// bucket. Run by the control API at start; other services only use what exists.
    pub async fn ensure_streams(&self) -> Result<()> {
        for spec in subjects::ALL_STREAMS {
            self.ensure_stream(spec).await?;
        }
        self.js
            .create_key_value(jetstream::kv::Config {
                bucket: subjects::LOCKS_BUCKET.to_string(),
                history: 1,
                max_age: subjects::LOCK_TTL,
                ..Default::default()
            })
            .await
            .map_err(CommonError::bus)?;
        Ok(())
    }

    async fn ensure_stream(&self, spec: StreamSpec) -> Result<()> {
        self.js
            .get_or_create_stream(jetstream::stream::Config {
                name: spec.name.to_string(),
                subjects: spec.subjects.iter().map(|s| (*s).to_string()).collect(),
                max_age: spec.max_age,
                duplicate_window: subjects::DUPLICATE_WINDOW,
                storage: jetstream::stream::StorageType::File,
                ..Default::default()
            })
            .await
            .map_err(CommonError::bus)?;
        tracing::debug!(stream = spec.name, "stream ready");
        Ok(())
    }

    /// Publishes an envelope to a stream and waits for the server's acknowledgement. The
    /// envelope's id goes in `Nats-Msg-Id`, so a second publish of the same event inside
    /// the duplicate window is dropped by the server.
    pub async fn publish<T: Serialize>(&self, subject: &str, envelope: &Envelope<T>) -> Result<()> {
        let span = process!(debug, "bus.publish", subject, event_id = %envelope.id);
        observe(span, self.send(subject, envelope)).await
    }

    async fn send<T: Serialize>(&self, subject: &str, envelope: &Envelope<T>) -> Result<()> {
        let payload = envelope.encode()?;
        let mut headers = HeaderMap::new();
        headers.insert("Nats-Msg-Id", envelope.id.as_str());
        headers.insert(trace_id::EVENT_HEADER, trace_id::current_or_new().as_str());
        let ack = self
            .js
            .publish_with_headers(subject.to_string(), headers, payload.into())
            .await
            .map_err(CommonError::bus)?;
        tokio::time::timeout(PUBLISH_ACK_TIMEOUT, ack)
            .await
            .map_err(|_| CommonError::Bus(format!("no acknowledgement for {subject}")))?
            .map_err(CommonError::bus)?;
        Ok(())
    }

    /// Wraps a payload in a fresh envelope and publishes it.
    pub async fn emit<T: Serialize>(&self, subject: &str, kind: &str, payload: T) -> Result<()> {
        let envelope = Envelope::new(kind, &self.source, payload);
        self.publish(subject, &envelope).await
    }

    /// Core NATS, no stream: status and heartbeats nobody needs to replay.
    pub async fn publish_core<T: Serialize>(&self, subject: &str, payload: &T) -> Result<()> {
        let bytes = serde_json::to_vec(payload)?;
        self.client
            .publish(subject.to_string(), bytes.into())
            .await
            .map_err(CommonError::bus)
    }

    /// Request-reply over core NATS with a timeout.
    pub async fn request<Req: Serialize, Rep: DeserializeOwned>(
        &self,
        subject: &str,
        request: &Req,
        timeout: Duration,
    ) -> Result<Rep> {
        let bytes = serde_json::to_vec(request)?;
        let reply = tokio::time::timeout(
            timeout,
            self.client.request(subject.to_string(), bytes.into()),
        )
        .await
        .map_err(|_| CommonError::Request {
            subject: subject.to_string(),
            reason: format!("no reply within {} s", timeout.as_secs()),
        })?
        .map_err(|error| CommonError::Request {
            subject: subject.to_string(),
            reason: error.to_string(),
        })?;
        Ok(serde_json::from_slice(&reply.payload)?)
    }

    /// Raises an alert for the bot (`evt.alert.<level>`).
    pub async fn alert(
        &self,
        level: AlertLevel,
        code: &str,
        message: impl Into<String>,
        details: serde_json::Value,
    ) -> Result<()> {
        let alert = Alert {
            level,
            code: code.to_string(),
            service: self.source.clone(),
            message: message.into(),
            details,
        };
        let subject = subjects::alert(level.as_str());
        self.emit(&subject, &subject, alert).await
    }
}

/// What a handler says about a message it could not finish.
#[derive(Debug)]
pub enum HandlerError {
    /// Try again later (a database that is restarting, a model that timed out).
    Retry(String),
    /// Will never succeed (a payload that does not parse, a file that is gone).
    Fatal(String),
}

impl HandlerError {
    pub fn retry(error: impl std::fmt::Display) -> Self {
        Self::Retry(error.to_string())
    }
    pub fn fatal(error: impl std::fmt::Display) -> Self {
        Self::Fatal(error.to_string())
    }
}

pub type HandlerResult = std::result::Result<(), HandlerError>;

/// One delivered message.
pub struct Delivery {
    pub subject: String,
    pub payload: Bytes,
    /// 1 on the first delivery.
    pub attempt: i64,
    message: jetstream::Message,
}

impl Delivery {
    /// The payload as an envelope; a payload that does not parse is fatal.
    pub fn envelope<T: DeserializeOwned>(&self) -> std::result::Result<Envelope<T>, HandlerError> {
        Envelope::decode(&self.payload).map_err(HandlerError::fatal)
    }

    /// Tells the server the handler is still working, restarting the ack-wait clock. Long
    /// handlers (a transcription) call it every minute or so.
    pub async fn in_progress(&self) {
        if let Err(error) = self.message.ack_with(AckKind::Progress).await {
            tracing::warn!(subject = %self.subject, %error, "could not extend the ack wait");
        }
    }
}

#[async_trait]
pub trait Handler: Send + Sync {
    async fn handle(&self, delivery: &Delivery) -> HandlerResult;
}

/// Where a job that failed for good is written (Postgres `failed_jobs`).
#[async_trait]
pub trait FailedJobSink: Send + Sync {
    async fn record(&self, stream: &str, subject: &str, payload: &[u8], error: &str, attempts: i64);
}

/// A durable pull consumer.
#[derive(Debug, Clone)]
pub struct ConsumerSpec {
    pub stream: &'static str,
    pub durable: &'static str,
    pub filter_subjects: Vec<String>,
    /// Messages handled at once. 1 for GPU work; more for cheap CPU work.
    pub concurrency: usize,
    pub ack_wait: Duration,
}

impl ConsumerSpec {
    pub fn new(stream: &'static str, durable: &'static str, filters: &[&str]) -> Self {
        Self {
            stream,
            durable,
            filter_subjects: filters.iter().map(|f| (*f).to_string()).collect(),
            concurrency: 1,
            ack_wait: subjects::ACK_WAIT,
        }
    }

    pub fn concurrency(mut self, concurrency: usize) -> Self {
        self.concurrency = concurrency.max(1);
        self
    }

    pub fn ack_wait(mut self, ack_wait: Duration) -> Self {
        self.ack_wait = ack_wait;
        self
    }
}

/// Runs a consumer until `cancel` fires. Returns an error only when the consumer itself
/// cannot be created or its message stream breaks; a failing message never ends the loop.
pub async fn run_consumer(
    bus: &Bus,
    spec: ConsumerSpec,
    handler: Arc<dyn Handler>,
    failed: Arc<dyn FailedJobSink>,
    cancel: CancellationToken,
) -> Result<()> {
    let stream = bus
        .js
        .get_stream(spec.stream)
        .await
        .map_err(CommonError::bus)?;
    let consumer: PullConsumer = stream
        .get_or_create_consumer(
            spec.durable,
            pull::Config {
                durable_name: Some(spec.durable.to_string()),
                filter_subjects: spec.filter_subjects.clone(),
                ack_policy: jetstream::consumer::AckPolicy::Explicit,
                ack_wait: spec.ack_wait,
                max_deliver: subjects::MAX_DELIVER,
                ..Default::default()
            },
        )
        .await
        .map_err(CommonError::bus)?;
    let messages = consumer.messages().await.map_err(CommonError::bus)?;
    tracing::info!(
        stream = spec.stream,
        consumer = spec.durable,
        "consumer started"
    );

    let tally = Tally::default();
    let messages = messages.take_until(cancel.cancelled_owned());
    let work = messages.for_each_concurrent(spec.concurrency, |next| {
        let (handler, failed, tally, spec) = (handler.as_ref(), failed.as_ref(), &tally, &spec);
        async move {
            match next {
                Ok(message) => deliver(bus, spec, message, handler, failed, tally).await,
                Err(error) => {
                    tracing::warn!(consumer = spec.durable, %error, "consumer stream error")
                }
            }
        }
    });
    tokio::pin!(work);
    let mut summary = tokio::time::interval(SUMMARY_EVERY);
    summary.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        tokio::select! {
            () = &mut work => break,
            _ = summary.tick() => tally.report(spec.durable),
        }
    }
    tally.report(spec.durable);
    tracing::info!(consumer = spec.durable, "consumer stopped");
    Ok(())
}

/// What a consumer got through since it last said so.
#[derive(Default)]
struct Tally {
    ok: AtomicU64,
    retried: AtomicU64,
    failed: AtomicU64,
    busy_ms: AtomicU64,
}

impl Tally {
    fn count(&self, outcome: &HandlerResult, final_attempt: bool, started: Instant) {
        let counter = match outcome {
            Ok(()) => &self.ok,
            Err(HandlerError::Retry(_)) if !final_attempt => &self.retried,
            Err(_) => &self.failed,
        };
        counter.fetch_add(1, Ordering::Relaxed);
        let elapsed = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
        self.busy_ms.fetch_add(elapsed, Ordering::Relaxed);
    }

    fn report(&self, consumer: &str) {
        let take = |counter: &AtomicU64| counter.swap(0, Ordering::Relaxed);
        let (ok, retried, failed) = (take(&self.ok), take(&self.retried), take(&self.failed));
        let busy_ms = take(&self.busy_ms);
        let handled = ok + retried + failed;
        if let Some(avg_ms) = busy_ms.checked_div(handled) {
            tracing::info!(consumer, ok, retried, failed, avg_ms, "messages handled");
        }
    }
}

/// One message, under the trace its sender gave it.
async fn deliver(
    bus: &Bus,
    spec: &ConsumerSpec,
    message: jetstream::Message,
    handler: &dyn Handler,
    failed: &dyn FailedJobSink,
    tally: &Tally,
) {
    let trace = trace_id::accept(
        message
            .headers
            .as_ref()
            .and_then(|headers| headers.get(trace_id::EVENT_HEADER))
            .map(|value| value.as_str()),
    );
    trace_id::scope(trace, process(bus, spec, message, handler, failed, tally)).await;
}

async fn process(
    bus: &Bus,
    spec: &ConsumerSpec,
    message: jetstream::Message,
    handler: &dyn Handler,
    failed: &dyn FailedJobSink,
    tally: &Tally,
) {
    let stream = spec.stream;
    let attempt = message.info().map(|info| info.delivered).unwrap_or(1);
    let delivery = Delivery {
        subject: message.subject.to_string(),
        payload: message.payload.clone(),
        attempt,
        message,
    };
    let span = process!(
        debug,
        "bus.handle",
        consumer = spec.durable,
        subject = %delivery.subject,
        attempt
    );
    let started = Instant::now();
    let outcome = observe(span, handler.handle(&delivery)).await;
    tally.count(&outcome, attempt >= subjects::MAX_DELIVER, started);
    let ack = match outcome {
        Ok(()) => delivery.message.ack().await,
        Err(HandlerError::Retry(reason)) if attempt < subjects::MAX_DELIVER => {
            let delay = backoff_for(attempt);
            tracing::warn!(subject = %delivery.subject, attempt, delay_s = delay.as_secs(), %reason, "retrying later");
            delivery.message.ack_with(AckKind::Nak(Some(delay))).await
        }
        Err(HandlerError::Retry(reason)) | Err(HandlerError::Fatal(reason)) => {
            tracing::error!(subject = %delivery.subject, attempt, %reason, "job failed for good");
            failed
                .record(
                    stream,
                    &delivery.subject,
                    &delivery.payload,
                    &reason,
                    attempt,
                )
                .await;
            let raised = bus
                .alert(
                    AlertLevel::Warning,
                    "job_failed",
                    format!("A job on {} failed {attempt} times and was set aside.", delivery.subject),
                    serde_json::json!({ "stream": stream, "subject": delivery.subject, "attempts": attempt }),
                )
                .await;
            if let Err(error) = raised {
                tracing::warn!(%error, "could not raise the job_failed alert");
            }
            delivery.message.ack_with(AckKind::Term).await
        }
    };
    if let Err(error) = ack {
        tracing::warn!(subject = %delivery.subject, %error, "acknowledgement failed; the message will come again");
    }
}

fn backoff_for(attempt: i64) -> Duration {
    let index = usize::try_from(attempt.saturating_sub(1)).unwrap_or(0);
    subjects::BACKOFF
        .get(index)
        .copied()
        .unwrap_or(subjects::BACKOFF[subjects::BACKOFF.len() - 1])
}

#[cfg(test)]
mod tests;

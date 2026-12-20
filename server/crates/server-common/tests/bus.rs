mod support;

use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use serde_json::json;
use server_common::bus::{
    ConsumerSpec, Delivery, FailedJobSink, Handler, HandlerError, HandlerResult, run_consumer,
};
use server_common::events::Envelope;
use server_common::subjects;
use tokio_util::sync::CancellationToken;

#[derive(Default)]
struct Script {
    attempts: Mutex<Vec<i64>>,
    outcomes: Mutex<Vec<HandlerResult>>,
}

struct Scripted(Arc<Script>);

#[async_trait]
impl Handler for Scripted {
    async fn handle(&self, delivery: &Delivery) -> HandlerResult {
        self.0.attempts.lock().unwrap().push(delivery.attempt);
        let mut outcomes = self.0.outcomes.lock().unwrap();
        if outcomes.is_empty() {
            Ok(())
        } else {
            outcomes.remove(0)
        }
    }
}

#[derive(Default)]
struct Sink(Mutex<Vec<(String, String, String, i64)>>);

#[async_trait]
impl FailedJobSink for Sink {
    async fn record(
        &self,
        stream: &str,
        subject: &str,
        _payload: &[u8],
        error: &str,
        attempts: i64,
    ) {
        self.0.lock().unwrap().push((
            stream.to_string(),
            subject.to_string(),
            error.to_string(),
            attempts,
        ));
    }
}

fn spec() -> ConsumerSpec {
    ConsumerSpec::new("JOBS", "test-jobs", &[subjects::JOB_REINDEX])
        .ack_wait(Duration::from_secs(2))
}

async fn messages_in(bus: &server_common::bus::Bus, stream: &str) -> u64 {
    let mut stream = bus.jetstream().get_stream(stream).await.unwrap();
    stream.info().await.unwrap().state.messages
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn publishing_the_same_event_twice_stores_it_once() {
    let nats = support::start().await;
    let envelope = Envelope::with_id("reindex:1", subjects::JOB_REINDEX, "test", json!({}));
    nats.bus
        .publish(subjects::JOB_REINDEX, &envelope)
        .await
        .unwrap();
    nats.bus
        .publish(subjects::JOB_REINDEX, &envelope)
        .await
        .unwrap();
    assert_eq!(messages_in(&nats.bus, "JOBS").await, 1);
    nats.bus
        .emit(subjects::JOB_REINDEX, subjects::JOB_REINDEX, json!({}))
        .await
        .unwrap();
    assert_eq!(messages_in(&nats.bus, "JOBS").await, 2);
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn a_message_is_acknowledged_only_after_the_handler_finished() {
    let nats = support::start().await;
    let script = Arc::new(Script::default());
    let cancel = CancellationToken::new();
    let task = {
        let bus = nats.bus.clone();
        let handler = Arc::new(Scripted(script.clone()));
        let cancel = cancel.clone();
        tokio::spawn(async move {
            run_consumer(&bus, spec(), handler, Arc::new(Sink::default()), cancel).await
        })
    };
    nats.bus
        .emit(subjects::JOB_REINDEX, subjects::JOB_REINDEX, json!({}))
        .await
        .unwrap();
    let seen = support::eventually(Duration::from_secs(10), || {
        !script.attempts.lock().unwrap().is_empty()
    })
    .await;
    assert!(seen);
    tokio::time::sleep(Duration::from_secs(5)).await;
    assert_eq!(
        *script.attempts.lock().unwrap(),
        vec![1],
        "an acknowledged message must not come again"
    );
    cancel.cancel();
    task.await.unwrap().unwrap();
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn a_retry_comes_again_after_the_first_backoff_with_a_higher_attempt() {
    let nats = support::start().await;
    let script = Arc::new(Script::default());
    script
        .outcomes
        .lock()
        .unwrap()
        .push(Err(HandlerError::retry("later")));
    let cancel = CancellationToken::new();
    let task = {
        let bus = nats.bus.clone();
        let handler = Arc::new(Scripted(script.clone()));
        let cancel = cancel.clone();
        tokio::spawn(async move {
            run_consumer(&bus, spec(), handler, Arc::new(Sink::default()), cancel).await
        })
    };
    nats.bus
        .emit(subjects::JOB_REINDEX, subjects::JOB_REINDEX, json!({}))
        .await
        .unwrap();
    let twice = support::eventually(Duration::from_secs(30), || {
        script.attempts.lock().unwrap().len() >= 2
    })
    .await;
    assert!(twice);
    assert_eq!(script.attempts.lock().unwrap()[..2], [1, 2]);
    cancel.cancel();
    task.await.unwrap().unwrap();
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn a_fatal_failure_is_recorded_alerted_and_never_redelivered() {
    let nats = support::start().await;
    let script = Arc::new(Script::default());
    script
        .outcomes
        .lock()
        .unwrap()
        .push(Err(HandlerError::fatal("bad payload")));
    let sink = Arc::new(Sink::default());
    let cancel = CancellationToken::new();
    let task = {
        let bus = nats.bus.clone();
        let handler = Arc::new(Scripted(script.clone()));
        let sink = sink.clone();
        let cancel = cancel.clone();
        tokio::spawn(async move { run_consumer(&bus, spec(), handler, sink, cancel).await })
    };
    nats.bus
        .emit(subjects::JOB_REINDEX, subjects::JOB_REINDEX, json!({}))
        .await
        .unwrap();
    let recorded = support::eventually(Duration::from_secs(10), || {
        !sink.0.lock().unwrap().is_empty()
    })
    .await;
    assert!(recorded);
    {
        let failures = sink.0.lock().unwrap();
        assert_eq!(failures[0].0, "JOBS");
        assert_eq!(failures[0].1, subjects::JOB_REINDEX);
        assert_eq!(failures[0].2, "bad payload");
        assert_eq!(failures[0].3, 1);
    }
    tokio::time::sleep(Duration::from_secs(5)).await;
    assert_eq!(script.attempts.lock().unwrap().len(), 1);
    assert_eq!(messages_in(&nats.bus, "ALERT").await, 1);
    cancel.cancel();
    task.await.unwrap().unwrap();
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn a_request_gets_its_reply_and_a_silent_subject_times_out() {
    let nats = support::start().await;
    let client = nats.bus.client().clone();
    let mut subscription = client.subscribe("rpc.test").await.unwrap();
    tokio::spawn(async move {
        use futures::StreamExt;
        while let Some(message) = subscription.next().await {
            if let Some(reply) = message.reply {
                let _ = client.publish(reply, br#"{"n":2}"#.to_vec().into()).await;
            }
        }
    });
    let reply: serde_json::Value = nats
        .bus
        .request("rpc.test", &json!({}), Duration::from_secs(5))
        .await
        .unwrap();
    assert_eq!(reply["n"], 2);
    let silent: Result<serde_json::Value, _> = nats
        .bus
        .request("rpc.nobody", &json!({}), Duration::from_millis(300))
        .await;
    assert!(silent.is_err());
}

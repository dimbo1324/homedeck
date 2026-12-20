mod support;

use std::sync::Arc;

use analytics_service::counters::Counters;
use analytics_service::dups::DupIndex;
use analytics_service::flush::Flusher;
use analytics_service::jobs::JobsHandler;
use analytics_service::msg_handler::MsgHandler;
use analytics_service::threads;
use jiff::Timestamp;
use server_common::bus::{Bus, ConsumerSpec, FailedJobSink, Handler, run_consumer};
use server_common::config::HotConfig;
use server_common::env::NatsEnv;
use server_common::events::{MsgIngested, PeriodJob};
use server_common::subjects::{self, consumers};
use server_db::failed_jobs::PgFailedJobs;
use sqlx::PgPool;
use support::{NewMessage, add_chat, add_message, count, database, eventually, nats};
use tokio_util::sync::CancellationToken;

async fn bus(url: &str) -> Bus {
    let env = NatsEnv {
        url: url.to_string(),
        user: None,
        password: None,
    };
    let bus = Bus::connect(&env, "analytics-test").await.unwrap();
    bus.ensure_streams().await.unwrap();
    bus
}

fn spawn(
    bus: &Bus,
    spec: ConsumerSpec,
    handler: Arc<dyn Handler>,
    pool: &PgPool,
    cancel: &CancellationToken,
) {
    let (bus, cancel) = (bus.clone(), cancel.clone());
    let failed: Arc<dyn FailedJobSink> = Arc::new(PgFailedJobs(pool.clone()));
    tokio::spawn(async move { run_consumer(&bus, spec, handler, failed, cancel).await });
}

fn period(from: Timestamp, to: Timestamp) -> PeriodJob {
    PeriodJob {
        from: Some(from),
        to: Some(to),
        requested_by: "test".to_string(),
    }
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn ingested_events_reach_clusters_threads_and_the_days_line() {
    let db = database().await;
    let broker = nats().await;
    let bus = bus(&broker.url).await;
    let cancel = CancellationToken::new();
    let counters = Arc::new(Counters::default());
    let flusher = Arc::new(Flusher::new(db.pool.clone(), counters.clone()));
    let handler: Arc<dyn Handler> =
        Arc::new(MsgHandler::new(db.pool.clone(), counters, flusher.clone()));
    spawn(
        &bus,
        ConsumerSpec::new("MSG", consumers::ANALYTICS_MSG, &["msg.>"]),
        handler,
        &db.pool,
        &cancel,
    );

    add_chat(&db.pool, 1, None, false).await;
    let text = "Сегодня в банке открыли счёт нерезиденту без вида на жительство, нужен только паспорт и адрес проживания в Уругвае";
    for (msg, sender) in [(1i64, 1i64), (2, 2)] {
        let message = NewMessage::new(1, msg, "2026-12-01T10:00:00Z")
            .text(text)
            .sender(sender);
        let row = add_message(&db.pool, &message).await;
        let event = MsgIngested {
            chat_id: 1,
            msg_id: msg,
            date: row.at(),
            text: Some(text.to_string()),
            text_truncated: false,
            lang: None,
            text_hash: None,
            sender_id: Some(sender),
            reply_to: None,
            topic_id: None,
            grouped_id: None,
            forwarded: false,
            service: None,
            media_type: None,
            url_count: 0,
        };
        let subject = subjects::msg_ingested(1);
        bus.emit(&subject, &subject, event).await.unwrap();
    }

    eventually("the cluster", || async {
        count(&db.pool, "SELECT count(*) FROM dup_clusters").await == 1
    })
    .await;
    flusher.flush().await.unwrap();
    assert_eq!(
        count(
            &db.pool,
            "SELECT messages::bigint FROM chat_daily WHERE chat_id = 1"
        )
        .await,
        2
    );
    assert_eq!(
        count(&db.pool, "SELECT count(*) FROM thread_members").await,
        2
    );
    cancel.cancel();
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn the_rollups_job_fills_weeks_months_and_missing_days_and_the_hot_job_stores_items() {
    let db = database().await;
    let broker = nats().await;
    let bus = bus(&broker.url).await;
    let cancel = CancellationToken::new();
    let handler: Arc<dyn Handler> = Arc::new(JobsHandler::new(
        db.pool.clone(),
        HotConfig::default(),
        cancel.clone(),
    ));
    spawn(
        &bus,
        ConsumerSpec::new(
            "JOBS",
            consumers::ANALYTICS_JOBS,
            &[subjects::JOB_ROLLUPS, subjects::JOB_HOT],
        ),
        handler,
        &db.pool,
        &cancel,
    );

    add_chat(&db.pool, 1, None, false).await;
    let dups = DupIndex::new(db.pool.clone());
    let mut rows = Vec::new();
    for (msg, sender, offset) in [(1i64, 1i64, 0), (2, 2, 5), (3, 3, 10)] {
        let message = NewMessage::new(1, msg, &format!("2026-12-01T10:{:02}:00Z", offset))
            .text("обсуждение открытия счёта в банке для нерезидентов")
            .sender(sender)
            .reply_to(if msg == 1 { 0 } else { 1 })
            .views(500);
        let mut message = message;
        if msg == 1 {
            message.reply_to = None;
        }
        rows.push(add_message(&db.pool, &message).await);
    }
    for row in &rows {
        let mut tx = db.pool.begin().await.unwrap();
        threads::assign(&mut tx, row).await.unwrap();
        tx.commit().await.unwrap();
        dups.sync(row).await.unwrap();
    }
    sqlx::query("INSERT INTO term_daily (day, chat_id, term, count) VALUES ('2026-12-01', 1, 'счёта', 4), ('2026-12-02', 1, 'счёта', 2)")
        .execute(&db.pool)
        .await
        .unwrap();

    let from = support::at("2026-11-30T00:00:00Z");
    let to = support::at("2026-12-10T00:00:00Z");
    let envelope_subject = subjects::JOB_ROLLUPS;
    bus.emit(envelope_subject, envelope_subject, period(from, to))
        .await
        .unwrap();
    eventually("the week roll-up", || async {
        count(
            &db.pool,
            "SELECT count(*) FROM term_rollups WHERE grain = 'week'",
        )
        .await
            >= 1
    })
    .await;
    assert!(
        count(
            &db.pool,
            "SELECT count(*) FROM term_rollups WHERE grain = 'month'"
        )
        .await
            >= 1
    );
    assert_eq!(
        count(
            &db.pool,
            "SELECT messages::bigint FROM chat_daily WHERE day = '2026-12-01'"
        )
        .await,
        3
    );

    let window_from = support::at("2026-12-01T00:00:00Z");
    let window_to = support::at("2026-12-02T00:00:00Z");
    bus.emit(
        subjects::JOB_HOT,
        subjects::JOB_HOT,
        period(window_from, window_to),
    )
    .await
    .unwrap();
    eventually("hot items", || async {
        count(&db.pool, "SELECT count(*) FROM hot_items").await >= 1
    })
    .await;
    let (item_type, features): (String, serde_json::Value) = sqlx::query_as(
        "SELECT item_type, features FROM hot_items WHERE item_type = 'thread' LIMIT 1",
    )
    .fetch_one(&db.pool)
    .await
    .unwrap();
    assert_eq!(item_type, "thread");
    assert_eq!(features["features"]["msgs"], 3.0);
    assert_eq!(features["chat_ids"], serde_json::json!([1]));
    cancel.cancel();
}

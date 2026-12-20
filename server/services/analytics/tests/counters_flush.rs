mod support;

use std::sync::Arc;

use analytics_service::counters::{Counters, Observation};
use analytics_service::flush::Flusher;
use analytics_service::sketch::{CountMin, HyperLogLog, TopK};
use support::{at, count, database};

fn observation(sender: i64, text: &str) -> Observation<'_> {
    Observation {
        chat_id: 7,
        at: at("2026-12-20T10:00:00Z"),
        text: Some(text),
        sender_id: Some(sender),
        is_reply: sender == 2,
        views: 100,
        forwards: 2,
        reactions: 3,
    }
}

const TEXT: &str = "открытие счёта нерезидентам в уругвайском банке без вида на жительство";

#[tokio::test]
#[ignore = "needs Docker"]
async fn a_flush_writes_sketches_top_terms_and_the_days_line() {
    let db = database().await;
    let counters = Arc::new(Counters::default());
    let flusher = Flusher::new(db.pool.clone(), counters.clone());
    for sender in [1, 2, 2] {
        counters.observe(&observation(sender, TEXT));
    }
    assert_eq!(flusher.flush().await.unwrap(), 1);
    assert_eq!(counters.live(), 0);

    assert_eq!(
        count(&db.pool, "SELECT count(*) FROM sketches WHERE chat_id = 7").await,
        3
    );
    let (messages, authors, replies, views): (i32, i32, i32, i64) = sqlx::query_as(
        "SELECT messages, authors, replies, views FROM chat_daily WHERE chat_id = 7",
    )
    .fetch_one(&db.pool)
    .await
    .unwrap();
    assert_eq!((messages, authors, replies, views), (3, 2, 2, 300));
    let top: i32 =
        sqlx::query_scalar("SELECT count FROM term_daily WHERE chat_id = 7 AND term = 'банке'")
            .fetch_one(&db.pool)
            .await
            .unwrap();
    assert_eq!(top, 3);

    let cms: Vec<u8> = sqlx::query_scalar("SELECT data FROM sketches WHERE kind = 'cms'")
        .fetch_one(&db.pool)
        .await
        .unwrap();
    assert!(CountMin::decode(&cms).unwrap().total() > 0);
    let topk: Vec<u8> = sqlx::query_scalar("SELECT data FROM sketches WHERE kind = 'topk'")
        .fetch_one(&db.pool)
        .await
        .unwrap();
    assert!(!TopK::decode(&topk).unwrap().is_empty());
    let hll: Vec<u8> = sqlx::query_scalar("SELECT data FROM sketches WHERE kind = 'hll_authors'")
        .fetch_one(&db.pool)
        .await
        .unwrap();
    assert_eq!(HyperLogLog::decode(&hll).unwrap().estimate(), 2);
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn a_second_flush_merges_with_what_is_stored() {
    let db = database().await;
    let counters = Arc::new(Counters::default());
    let flusher = Flusher::new(db.pool.clone(), counters.clone());
    counters.observe(&observation(1, TEXT));
    flusher.flush().await.unwrap();
    counters.observe(&observation(3, TEXT));
    counters.observe(&observation(3, TEXT));
    flusher.flush().await.unwrap();

    let (messages, authors): (i32, i32) =
        sqlx::query_as("SELECT messages, authors FROM chat_daily WHERE chat_id = 7")
            .fetch_one(&db.pool)
            .await
            .unwrap();
    assert_eq!((messages, authors), (3, 2));
    let top: i32 = sqlx::query_scalar("SELECT count FROM term_daily WHERE term = 'банке'")
        .fetch_one(&db.pool)
        .await
        .unwrap();
    assert_eq!(top, 3);
    assert_eq!(flusher.flush().await.unwrap(), 0);
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn a_failed_write_keeps_the_delta_for_the_next_flush() {
    let db = database().await;
    let counters = Arc::new(Counters::default());
    let flusher = Flusher::new(db.pool.clone(), counters.clone());
    counters.observe(&observation(1, TEXT));
    sqlx::query("ALTER TABLE chat_daily RENAME TO chat_daily_away")
        .execute(&db.pool)
        .await
        .unwrap();
    assert!(flusher.flush().await.is_err());
    assert_eq!(counters.live(), 1);
    sqlx::query("ALTER TABLE chat_daily_away RENAME TO chat_daily")
        .execute(&db.pool)
        .await
        .unwrap();
    assert_eq!(flusher.flush().await.unwrap(), 1);
    assert_eq!(
        count(&db.pool, "SELECT messages::bigint FROM chat_daily").await,
        1
    );
}

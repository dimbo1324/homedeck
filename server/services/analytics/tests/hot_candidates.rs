mod support;

use analytics_service::hot::candidates;
use analytics_service::hot::enrich::enrich;
use analytics_service::hot::model::{Candidate, ItemKind, Scored, Window};
use analytics_service::hot::{score_window, store, trend};
use knowledge_core::hot::{Features, Penalties, Weights};
use knowledge_core::terms;
use serde_json::json;
use sqlx::PgPool;
use support::{add_chat, at, count, database};
use tokio_util::sync::CancellationToken;

fn window() -> Window {
    Window {
        from: at("2026-12-08T00:00:00Z"),
        to: at("2026-12-15T00:00:00Z"),
    }
}

#[derive(Clone)]
struct Row {
    msg: i64,
    sender: i64,
    day: &'static str,
    text: Option<&'static str>,
    reply_to: Option<i64>,
    text_hash: Option<i64>,
    media: Option<&'static str>,
    service: Option<&'static str>,
    views: i32,
    forwards: i32,
    reactions: i32,
}

impl Row {
    fn new(msg: i64, sender: i64) -> Self {
        Self {
            msg,
            sender,
            day: "2026-12-10",
            text: Some("открытие счёта в банке для нерезидентов"),
            reply_to: None,
            text_hash: None,
            media: None,
            service: None,
            views: 0,
            forwards: 0,
            reactions: 0,
        }
    }
    fn day(mut self, day: &'static str) -> Self {
        self.day = day;
        self
    }
    fn text(mut self, text: Option<&'static str>) -> Self {
        self.text = text;
        self
    }
    fn reply_to(mut self, parent: i64) -> Self {
        self.reply_to = Some(parent);
        self
    }
    fn hash(mut self, hash: i64) -> Self {
        self.text_hash = Some(hash);
        self
    }
    fn media(mut self, kind: &'static str) -> Self {
        self.media = Some(kind);
        self
    }
    fn service(mut self) -> Self {
        self.service = Some("join");
        self
    }
    fn stats(mut self, views: i32, forwards: i32, reactions: i32) -> Self {
        (self.views, self.forwards, self.reactions) = (views, forwards, reactions);
        self
    }
}

async fn insert(pool: &PgPool, chat: i64, thread: Option<i64>, row: &Row) {
    let date = at(&format!("{}T12:00:00Z", row.day));
    sqlx::query("SELECT hd_ensure_month_partition($1)")
        .bind(server_db::to_db(date))
        .execute(pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO messages (chat_id, msg_id, date, text, sender_id, reply_to, thread_id, text_hash, media, service, views, forwards, reactions_total)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13)",
    )
    .bind(chat)
    .bind(row.msg)
    .bind(server_db::to_db(date))
    .bind(row.text)
    .bind(row.sender)
    .bind(row.reply_to)
    .bind(thread)
    .bind(row.text_hash)
    .bind(row.media.map(|kind| json!({ "type": kind })))
    .bind(row.service)
    .bind(row.views)
    .bind(row.forwards)
    .bind(row.reactions)
    .execute(pool)
    .await
    .unwrap();
}

async fn thread(pool: &PgPool, chat: i64, thread_id: i64, rows: &[Row]) {
    for row in rows {
        insert(pool, chat, Some(thread_id), row).await;
    }
    sqlx::query(
        "INSERT INTO threads (thread_id, chat_id, root_msg_id, msg_count, authors, first_at, last_at)
         SELECT $2, $1, min(msg_id), count(*), count(DISTINCT sender_id), min(date), max(date)
         FROM messages WHERE chat_id = $1 AND thread_id = $2",
    )
    .bind(chat)
    .bind(thread_id)
    .execute(pool)
    .await
    .unwrap();
}

async fn cluster(pool: &PgPool, members: &[(i64, i64)], copies: i32) -> i64 {
    let (cluster_id,): (i64,) = sqlx::query_as(
        "INSERT INTO dup_clusters (first_chat_id, first_msg_id, first_at, last_at, copies, chats, chat_ids)
         VALUES ($1, $2, '2026-12-01T00:00:00Z', '2026-12-14T00:00:00Z', $3, 1, '{}') RETURNING cluster_id",
    )
    .bind(members[0].0)
    .bind(members[0].1)
    .bind(copies)
    .fetch_one(pool)
    .await
    .unwrap();
    for (chat, msg) in members {
        sqlx::query("INSERT INTO dup_members (chat_id, msg_id, cluster_id, exact) VALUES ($1, $2, $3, true)")
            .bind(chat)
            .bind(msg)
            .bind(cluster_id)
            .execute(pool)
            .await
            .unwrap();
    }
    cluster_id
}

async fn topic(
    pool: &PgPool,
    members: &[(i64, i64)],
    period: (&str, &str),
    keywords: &[&str],
) -> i64 {
    let keywords: Vec<String> = keywords.iter().map(|k| (*k).to_string()).collect();
    let (topic_id,): (i64,) = sqlx::query_as(
        "INSERT INTO topics (period_from, period_to, label, keywords, size) VALUES ($1, $2, 'Банки', $3, $4) RETURNING topic_id",
    )
    .bind(server_db::to_db(at(period.0)))
    .bind(server_db::to_db(at(period.1)))
    .bind(&keywords)
    .bind(members.len() as i32)
    .fetch_one(pool)
    .await
    .unwrap();
    for (chat, msg) in members {
        sqlx::query("INSERT INTO message_topics (chat_id, msg_id, topic_id, score) VALUES ($1, $2, $3, 0.9)")
            .bind(chat)
            .bind(msg)
            .bind(topic_id)
            .execute(pool)
            .await
            .unwrap();
    }
    topic_id
}

fn thread_kind(candidates: &[Candidate], thread_id: i64) -> &Candidate {
    candidates
        .iter()
        .find(|c| matches!(c.kind, ItemKind::Thread { thread_id: id, .. } if id == thread_id))
        .unwrap_or_else(|| panic!("thread {thread_id} is not a candidate"))
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn a_threads_counts_come_from_its_messages_in_the_window() {
    let db = database().await;
    add_chat(&db.pool, 1, None, false).await;
    thread(
        &db.pool,
        1,
        10,
        &[
            Row::new(10, 1).stats(100, 1, 2),
            Row::new(11, 2).reply_to(10).stats(200, 2, 3),
            Row::new(12, 3).reply_to(10),
            Row::new(13, 3).day("2026-12-01"),
        ],
    )
    .await;
    let found = candidates::threads(&db.pool, window()).await.unwrap();
    let features = thread_kind(&found, 10).features;
    assert_eq!(
        (features.msgs, features.authors, features.replies),
        (3.0, 3.0, 2.0)
    );
    assert_eq!(
        (
            features.views,
            features.forwards,
            features.reactions,
            features.chats
        ),
        (300.0, 3.0, 5.0, 1.0)
    );
    assert!(!features.spam && !features.service && !features.stickers_only);
    assert_eq!(thread_kind(&found, 10).chat_ids, vec![1]);
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn one_sender_repeating_a_text_is_spam_but_many_senders_are_not() {
    let db = database().await;
    add_chat(&db.pool, 1, None, false).await;
    let spam: Vec<Row> = (20..24).map(|m| Row::new(m, 7).hash(42)).collect();
    let chorus: Vec<Row> = (30..34).map(|m| Row::new(m, m).hash(43)).collect();
    let few: Vec<Row> = (40..42).map(|m| Row::new(m, 7).hash(44)).collect();
    thread(&db.pool, 1, 20, &spam).await;
    thread(&db.pool, 1, 30, &chorus).await;
    thread(&db.pool, 1, 40, &few).await;
    let found = candidates::threads(&db.pool, window()).await.unwrap();
    assert!(thread_kind(&found, 20).features.spam);
    assert!(!thread_kind(&found, 30).features.spam);
    assert!(
        !thread_kind(&found, 40).features.spam,
        "two repeats are not enough"
    );
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn a_thread_of_only_stickers_is_flagged_and_one_with_text_is_not() {
    let db = database().await;
    add_chat(&db.pool, 1, None, false).await;
    let stickers: Vec<Row> = (50..53)
        .map(|m| Row::new(m, m).text(None).media("sticker"))
        .collect();
    let mixed = vec![
        Row::new(60, 1).text(None).media("sticker"),
        Row::new(61, 2).text(Some("а это текст сообщения")),
    ];
    let photos = vec![
        Row::new(70, 1).text(None).media("photo"),
        Row::new(71, 2).text(None).media("sticker"),
    ];
    thread(&db.pool, 1, 50, &stickers).await;
    thread(&db.pool, 1, 60, &mixed).await;
    thread(&db.pool, 1, 70, &photos).await;
    let found = candidates::threads(&db.pool, window()).await.unwrap();
    assert!(thread_kind(&found, 50).features.stickers_only);
    assert!(!thread_kind(&found, 60).features.stickers_only);
    assert!(!thread_kind(&found, 70).features.stickers_only);
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn service_messages_disabled_chats_and_old_threads_are_not_candidates() {
    let db = database().await;
    add_chat(&db.pool, 1, None, false).await;
    add_chat(&db.pool, 2, None, false).await;
    sqlx::query("UPDATE chats SET enabled = false WHERE chat_id = 2")
        .execute(&db.pool)
        .await
        .unwrap();
    thread(
        &db.pool,
        1,
        80,
        &[
            Row::new(80, 1).text(None).service(),
            Row::new(81, 2).text(None).service(),
        ],
    )
    .await;
    thread(
        &db.pool,
        1,
        90,
        &[Row::new(90, 1), Row::new(91, 2).service()],
    )
    .await;
    thread(&db.pool, 2, 100, &[Row::new(100, 1), Row::new(101, 2)]).await;
    thread(
        &db.pool,
        1,
        110,
        &[
            Row::new(110, 1).day("2026-11-01"),
            Row::new(111, 2).day("2026-11-01"),
        ],
    )
    .await;
    let found = candidates::threads(&db.pool, window()).await.unwrap();
    let ids: Vec<i64> = found
        .iter()
        .filter_map(|c| match c.kind {
            ItemKind::Thread { thread_id, .. } => Some(thread_id),
            _ => None,
        })
        .collect();
    assert_eq!(ids, vec![90]);
    assert_eq!(thread_kind(&found, 90).features.msgs, 1.0);
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn only_the_most_active_threads_survive_the_cap() {
    let db = database().await;
    add_chat(&db.pool, 1, None, false).await;
    sqlx::query("SELECT hd_ensure_month_partition('2026-12-10T00:00:00Z')")
        .execute(&db.pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO messages (chat_id, msg_id, date, text, sender_id, thread_id, views)
         SELECT 1, n, '2026-12-10T12:00:00Z', 'сообщение', n, n, n * 1000 FROM generate_series(1, 160) n",
    )
    .execute(&db.pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO threads (thread_id, chat_id, root_msg_id, msg_count, authors, first_at, last_at)
         SELECT n, 1, n, 1, 1, '2026-12-10T12:00:00Z', '2026-12-10T12:00:00Z' FROM generate_series(1, 160) n",
    )
    .execute(&db.pool)
    .await
    .unwrap();
    let found = candidates::threads(&db.pool, window()).await.unwrap();
    assert_eq!(found.len() as i64, candidates::PER_KIND_LIMIT);
    assert!(matches!(
        found[0].kind,
        ItemKind::Thread { thread_id: 160, .. }
    ));
    assert!(
        found
            .iter()
            .all(|c| !matches!(c.kind, ItemKind::Thread { thread_id, .. } if thread_id <= 10))
    );
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn clusters_need_two_copies_in_the_window_and_flag_one_sender_spam() {
    let db = database().await;
    add_chat(&db.pool, 1, None, false).await;
    add_chat(&db.pool, 2, None, false).await;
    for (chat, msg, sender) in [
        (1, 1, 1),
        (1, 2, 2),
        (2, 3, 3),
        (1, 4, 9),
        (1, 5, 9),
        (1, 6, 9),
        (1, 7, 1),
        (1, 8, 2),
        (1, 9, 1),
    ] {
        insert(&db.pool, chat, None, &Row::new(msg, sender)).await;
    }
    let spread = cluster(&db.pool, &[(1, 1), (1, 2), (2, 3)], 3).await;
    let spam = cluster(&db.pool, &[(1, 4), (1, 5), (1, 6)], 3).await;
    let single = cluster(&db.pool, &[(1, 7), (1, 8)], 1).await;
    insert(&db.pool, 1, None, &Row::new(20, 1).day("2026-11-02")).await;
    insert(&db.pool, 1, None, &Row::new(21, 2).day("2026-11-02")).await;
    insert(&db.pool, 1, None, &Row::new(22, 2).day("2026-11-02")).await;
    let old = cluster(&db.pool, &[(1, 20), (1, 21)], 2).await;
    let lonely = cluster(&db.pool, &[(1, 9), (1, 22)], 2).await;

    let found = candidates::clusters(&db.pool, window()).await.unwrap();
    let by_id = |id: i64| {
        found
            .iter()
            .find(|c| c.kind == ItemKind::Cluster { cluster_id: id })
    };
    let spread = by_id(spread).unwrap();
    assert_eq!(
        (
            spread.features.msgs,
            spread.features.authors,
            spread.features.chats
        ),
        (3.0, 3.0, 2.0)
    );
    assert_eq!(spread.chat_ids, vec![1, 2]);
    assert!(!spread.features.spam);
    assert!(by_id(spam).unwrap().features.spam);
    assert!(
        by_id(single).is_none(),
        "a cluster with one recorded copy is not a candidate"
    );
    assert!(by_id(old).is_none());
    assert!(
        by_id(lonely).is_none(),
        "one member in the window is not a repetition"
    );
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn topics_overlapping_the_window_carry_their_keywords_and_service_share() {
    let db = database().await;
    add_chat(&db.pool, 1, None, false).await;
    for (msg, sender, reply) in [(1, 1, None), (2, 2, Some(1)), (3, 3, Some(1))] {
        let mut row = Row::new(msg, sender);
        row.reply_to = reply;
        insert(&db.pool, 1, None, &row).await;
    }
    for msg in 4..=6 {
        insert(&db.pool, 1, None, &Row::new(msg, 1).text(None).service()).await;
    }
    insert(&db.pool, 1, None, &Row::new(7, 1)).await;
    let good = topic(
        &db.pool,
        &[(1, 1), (1, 2), (1, 3)],
        ("2026-12-07T00:00:00Z", "2026-12-16T00:00:00Z"),
        &["Банк", "Счёт"],
    )
    .await;
    let noisy = topic(
        &db.pool,
        &[(1, 4), (1, 5), (1, 6)],
        ("2026-12-07T00:00:00Z", "2026-12-16T00:00:00Z"),
        &["вступил"],
    )
    .await;
    let elsewhere = topic(
        &db.pool,
        &[(1, 1), (1, 2)],
        ("2026-10-01T00:00:00Z", "2026-10-08T00:00:00Z"),
        &["старое"],
    )
    .await;
    let tiny = topic(
        &db.pool,
        &[(1, 7)],
        ("2026-12-07T00:00:00Z", "2026-12-16T00:00:00Z"),
        &["один"],
    )
    .await;

    let found = candidates::topics(&db.pool, window()).await.unwrap();
    let by_id = |id: i64| {
        found
            .iter()
            .find(|c| c.kind == ItemKind::Topic { topic_id: id })
    };
    let good = by_id(good).unwrap();
    assert_eq!((good.features.msgs, good.features.replies), (3.0, 2.0));
    assert_eq!(good.label.as_deref(), Some("Банки"));
    assert_eq!(good.terms, vec!["банк".to_string(), "счет".to_string()]);
    assert!(!good.features.service);
    assert!(by_id(noisy).unwrap().features.service);
    assert!(by_id(elsewhere).is_none() && by_id(tiny).is_none());
}

fn candidate_of(
    kind: ItemKind,
    chat_ids: Vec<i64>,
    features: Features,
    terms: Vec<String>,
) -> Candidate {
    Candidate {
        kind,
        chat_ids,
        features,
        terms,
        label: None,
        members: Vec::new(),
    }
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn enriching_a_thread_adds_relevance_terms_members_and_a_trend() {
    let db = database().await;
    add_chat(&db.pool, 1, None, false).await;
    let text = "открытие счёта в банке для нерезидентов";
    thread(
        &db.pool,
        1,
        10,
        &[
            Row::new(10, 1),
            Row::new(11, 2),
            Row::new(12, 3).stats(5000, 0, 0),
        ],
    )
    .await;
    for (msg, score) in [(10, 0.4), (11, 0.8)] {
        sqlx::query("INSERT INTO thread_members (chat_id, thread_id, msg_id) VALUES (1, 10, $1)")
            .bind(msg)
            .execute(&db.pool)
            .await
            .unwrap();
        sqlx::query("INSERT INTO relevance (chat_id, msg_id, profile_topic, score, decided_by) VALUES (1, $1, 'banks', $2, 'embed')")
            .bind(msg)
            .bind(score as f32)
            .execute(&db.pool)
            .await
            .unwrap();
    }
    for term in terms::terms(text) {
        for (day, n) in [
            ("2026-12-14", 40),
            ("2026-12-07", 2),
            ("2026-11-30", 3),
            ("2026-11-23", 2),
        ] {
            sqlx::query(
                "INSERT INTO term_daily (day, chat_id, term, count) VALUES ($1::date, 1, $2, $3)",
            )
            .bind(day)
            .bind(&term)
            .bind(n)
            .execute(&db.pool)
            .await
            .unwrap();
        }
    }
    let mut found = candidates::threads(&db.pool, window())
        .await
        .unwrap()
        .remove(0);
    enrich(&db.pool, window(), 3, &mut found).await.unwrap();
    assert!((found.features.relevance - 0.8).abs() < 1e-6);
    assert!(!found.terms.is_empty() && found.terms.len() <= 5);
    assert!(
        found.features.z_trend > 3.0,
        "z = {}",
        found.features.z_trend
    );
    assert_eq!(
        found.members[0],
        (1, 12),
        "the most viewed message leads the sample"
    );
    assert_eq!(found.members.len(), 3);
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn enriching_a_cluster_counts_replies_and_trends_by_copies_per_period() {
    let db = database().await;
    add_chat(&db.pool, 1, None, false).await;
    insert(&db.pool, 1, None, &Row::new(1, 1)).await;
    insert(&db.pool, 1, None, &Row::new(2, 2)).await;
    insert(&db.pool, 1, None, &Row::new(3, 3).reply_to(1)).await;
    insert(
        &db.pool,
        1,
        None,
        &Row::new(4, 3).reply_to(2).day("2026-12-12"),
    )
    .await;
    insert(&db.pool, 1, None, &Row::new(5, 1).day("2026-12-03")).await;
    let id = cluster(&db.pool, &[(1, 1), (1, 2), (1, 5)], 3).await;
    let mut found = candidates::clusters(&db.pool, window())
        .await
        .unwrap()
        .remove(0);
    assert_eq!(found.kind, ItemKind::Cluster { cluster_id: id });
    enrich(&db.pool, window(), 3, &mut found).await.unwrap();
    assert_eq!(found.features.replies, 2.0);
    assert!(found.features.z_trend > 0.5);
    assert_eq!(found.members.first(), Some(&(1, 1)));
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn enriching_a_topic_estimates_its_authors() {
    let db = database().await;
    add_chat(&db.pool, 1, None, false).await;
    for (msg, sender) in [(1, 1), (2, 2), (3, 2), (4, 3)] {
        insert(&db.pool, 1, None, &Row::new(msg, sender)).await;
    }
    topic(
        &db.pool,
        &[(1, 1), (1, 2), (1, 3), (1, 4)],
        ("2026-12-07T00:00:00Z", "2026-12-16T00:00:00Z"),
        &["банк"],
    )
    .await;
    let mut found = candidates::topics(&db.pool, window())
        .await
        .unwrap()
        .remove(0);
    enrich(&db.pool, window(), 3, &mut found).await.unwrap();
    assert_eq!(found.features.authors, 3.0);
    assert_eq!(found.members.len(), 4);
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn the_trend_of_a_term_without_history_or_without_terms_is_zero() {
    let db = database().await;
    add_chat(&db.pool, 1, None, false).await;
    assert_eq!(
        trend::term_z(&db.pool, &[1], &[], window(), 8)
            .await
            .unwrap(),
        0.0
    );
    assert_eq!(
        trend::term_z(&db.pool, &[], &["банк".to_string()], window(), 8)
            .await
            .unwrap(),
        0.0
    );
    assert_eq!(
        trend::term_z(&db.pool, &[1], &["банк".to_string()], window(), 8)
            .await
            .unwrap(),
        0.0
    );
    sqlx::query(
        "INSERT INTO term_daily (day, chat_id, term, count) VALUES ('2026-12-14', 1, 'банк', 9)",
    )
    .execute(&db.pool)
    .await
    .unwrap();
    assert_eq!(
        trend::term_z(&db.pool, &[1], &["банк".to_string()], window(), 8)
            .await
            .unwrap(),
        9.0
    );
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn equal_periods_before_the_window_are_the_history() {
    let db = database().await;
    add_chat(&db.pool, 1, None, false).await;
    for (day, n) in [
        ("2026-12-14", 30),
        ("2026-12-10", 10),
        ("2026-12-05", 4),
        ("2026-11-27", 5),
        ("2026-11-12", 100),
    ] {
        sqlx::query(
            "INSERT INTO term_daily (day, chat_id, term, count) VALUES ($1::date, 1, 'банк', $2)",
        )
        .bind(day)
        .bind(n)
        .execute(&db.pool)
        .await
        .unwrap();
    }
    let narrow = trend::term_z(&db.pool, &[1], &["банк".to_string()], window(), 2)
        .await
        .unwrap();
    let wide = trend::term_z(&db.pool, &[1], &["банк".to_string()], window(), 8)
        .await
        .unwrap();
    assert!(narrow > 0.0 && wide > 0.0 && narrow != wide);
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn a_window_is_scored_in_descending_order_and_a_cancelled_run_stops() {
    let db = database().await;
    add_chat(&db.pool, 1, None, false).await;
    thread(&db.pool, 1, 10, &[Row::new(10, 1)]).await;
    thread(
        &db.pool,
        1,
        20,
        &[
            Row::new(20, 1),
            Row::new(21, 2),
            Row::new(22, 3),
            Row::new(23, 4),
        ],
    )
    .await;
    let weights = Weights {
        msgs: 1.0,
        authors: 1.5,
        replies: 1.0,
        views: 0.5,
        forwards: 0.5,
        reactions: 0.5,
        spread: 1.0,
        trend: 1.0,
        relevance: 2.0,
    };
    let penalties = Penalties {
        spam: 3.0,
        service: 5.0,
        stickers_only: 5.0,
    };
    let cancel = CancellationToken::new();
    let scored = score_window(&db.pool, window(), 8, &weights, &penalties, &cancel)
        .await
        .unwrap();
    assert!(scored.len() >= 2 && scored[0].score >= scored[1].score);
    assert!(matches!(
        scored[0].candidate.kind,
        ItemKind::Thread { thread_id: 20, .. }
    ));
    cancel.cancel();
    assert!(
        score_window(&db.pool, window(), 8, &weights, &penalties, &cancel)
            .await
            .is_err()
    );
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn replacing_a_window_drops_its_stale_rows_and_leaves_other_windows_alone() {
    let db = database().await;
    let make = |id: i64, score: f64| Scored {
        candidate: candidate_of(
            ItemKind::Thread {
                chat_id: 1,
                thread_id: id,
            },
            vec![1],
            Features {
                msgs: 2.0,
                ..Features::default()
            },
            vec!["банк".to_string()],
        ),
        score,
    };
    let other = Window {
        from: at("2026-12-01T00:00:00Z"),
        to: at("2026-12-02T00:00:00Z"),
    };
    store::replace(&db.pool, window(), &[make(1, 5.0), make(2, 4.0)])
        .await
        .unwrap();
    store::replace(&db.pool, other, &[make(9, 1.0)])
        .await
        .unwrap();
    assert_eq!(count(&db.pool, "SELECT count(*) FROM hot_items").await, 3);

    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    store::replace(&db.pool, window(), &[make(1, 6.0)])
        .await
        .unwrap();
    assert_eq!(
        count(
            &db.pool,
            "SELECT count(*) FROM hot_items WHERE period_to = '2026-12-15T00:00:00Z'"
        )
        .await,
        1
    );
    assert_eq!(
        count(
            &db.pool,
            "SELECT count(*) FROM hot_items WHERE period_to = '2026-12-02T00:00:00Z'"
        )
        .await,
        1
    );
    let (score, features): (f64, serde_json::Value) =
        sqlx::query_as("SELECT score, features FROM hot_items WHERE item_id = '1:1'")
            .fetch_one(&db.pool)
            .await
            .unwrap();
    assert_eq!(score, 6.0);
    assert_eq!(features["features"]["msgs"], 2.0);
    assert_eq!(features["chat_ids"], json!([1]));
    assert_eq!(features["terms"], json!(["банк"]));
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn old_windows_are_pruned_after_three_days() {
    let db = database().await;
    let item = Scored {
        candidate: candidate_of(
            ItemKind::Topic { topic_id: 1 },
            vec![1],
            Features::default(),
            vec![],
        ),
        score: 1.0,
    };
    store::replace(&db.pool, window(), std::slice::from_ref(&item))
        .await
        .unwrap();
    store::replace(
        &db.pool,
        Window {
            from: at("2026-11-01T00:00:00Z"),
            to: at("2026-11-02T00:00:00Z"),
        },
        std::slice::from_ref(&item),
    )
    .await
    .unwrap();
    sqlx::query("UPDATE hot_items SET computed_at = now() - interval '4 days' WHERE period_to = '2026-11-02T00:00:00Z'")
        .execute(&db.pool)
        .await
        .unwrap();
    assert_eq!(store::prune(&db.pool).await.unwrap(), 1);
    assert_eq!(count(&db.pool, "SELECT count(*) FROM hot_items").await, 1);
}

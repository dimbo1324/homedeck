mod support;

use std::collections::BTreeMap;

use serde_json::json;
use server_common::events::DigestRewriteJob;
use server_common::ids::new_event_id;
use server_digest::hot_source::Kind;
use server_digest::profile::{central, centroid, member_ids};
use server_digest::{build, rewrite};
use support::*;

fn window() -> (jiff::Timestamp, jiff::Timestamp) {
    (at("2026-12-01T00:00:00Z"), at("2026-12-08T00:00:00Z"))
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn the_centroid_is_the_mean_of_the_embeddings_and_absent_without_any() {
    let world = world().await;
    add_chat(&world.pool, 1, None, false).await;
    assert_eq!(centroid(&world.pool, &[(1, 1)]).await.unwrap(), None);
    add_embedding(&world.pool, 1, 1, &[(0, 1.0)]).await;
    add_embedding(&world.pool, 1, 2, &[(1, 1.0)]).await;
    let mean = centroid(&world.pool, &[(1, 1), (1, 2), (1, 3)])
        .await
        .unwrap()
        .unwrap();
    assert_eq!(mean.len(), 1024);
    assert!((mean[0] - 0.5).abs() < 1e-3 && (mean[1] - 0.5).abs() < 1e-3 && mean[2].abs() < 1e-6);
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn the_central_members_are_the_closest_to_the_mean_and_the_unembedded_follow() {
    let world = world().await;
    add_chat(&world.pool, 1, None, false).await;
    for msg in 1..=4 {
        add_embedding(&world.pool, 1, msg, &[(0, 1.0), (10 + msg as usize, 0.1)]).await;
    }
    add_embedding(&world.pool, 1, 5, &[(1, 1.0)]).await;
    let ids: Vec<(i64, i64)> = (1..=7).map(|m| (1, m)).collect();
    let mean = centroid(&world.pool, &ids).await.unwrap().unwrap();

    let three = central(&world.pool, &ids, Some(&mean), 3).await.unwrap();
    assert_eq!(three.len(), 3);
    assert!(
        three.iter().all(|(_, msg)| (1..=4).contains(msg)),
        "the outlier is not central: {three:?}"
    );

    let all = central(&world.pool, &ids, Some(&mean), 7).await.unwrap();
    assert_eq!(all.len(), 7);
    assert_eq!(all[4], (1, 5), "the outlier is the farthest embedded one");
    assert_eq!(
        &all[5..],
        &[(1, 6), (1, 7)],
        "members without a vector follow in their own order"
    );

    let capped = central(&world.pool, &ids, Some(&mean), 5).await.unwrap();
    assert_eq!(capped.len(), 5);
    let blind = central(&world.pool, &ids, None, 3).await.unwrap();
    assert_eq!(blind, vec![(1, 1), (1, 2), (1, 3)]);
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn thread_members_are_capped_newest_first_and_restricted_to_scope_and_window() {
    let world = world().await;
    add_chat(&world.pool, 1, None, false).await;
    add_chat(&world.pool, 2, None, false).await;
    sqlx::query("SELECT hd_ensure_month_partition('2026-12-03T00:00:00Z')")
        .execute(&world.pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO messages (chat_id, msg_id, date, text, sender_id, thread_id)
         SELECT 1, n, '2026-12-03T00:00:00Z'::timestamptz + n * interval '1 minute', 'сообщение', 1, 7 FROM generate_series(1, 320) n",
    )
    .execute(&world.pool)
    .await
    .unwrap();
    sqlx::query("INSERT INTO messages (chat_id, msg_id, date, text, sender_id, thread_id) VALUES (1, 900, '2026-11-01T00:00:00Z', 'старое', 1, 7)")
        .execute(&world.pool)
        .await
        .unwrap();
    let (from, to) = window();
    let kind = Kind::Thread {
        chat_id: 1,
        thread_id: 7,
    };

    let members = member_ids(&world.pool, kind, from, to, &[1]).await.unwrap();
    assert_eq!(members.len(), 300);
    assert_eq!(members[0], (1, 320));
    assert!(!members.contains(&(1, 900)));
    assert!(
        member_ids(&world.pool, kind, from, to, &[2])
            .await
            .unwrap()
            .is_empty()
    );
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn cluster_and_topic_members_are_read_in_their_own_order() {
    let world = world().await;
    add_chat(&world.pool, 1, None, false).await;
    add_thread(&world.pool, 1, 10, &["раз", "два", "три"]).await;
    let (cluster_id,): (i64,) = sqlx::query_as(
        "INSERT INTO dup_clusters (first_chat_id, first_msg_id, first_at, last_at, copies, chats, chat_ids)
         VALUES (1, 10, now(), now(), 2, 1, '{1}') RETURNING cluster_id",
    )
    .fetch_one(&world.pool)
    .await
    .unwrap();
    for msg in [10, 11] {
        sqlx::query(
            "INSERT INTO dup_members (chat_id, msg_id, cluster_id, exact) VALUES (1, $1, $2, true)",
        )
        .bind(msg)
        .bind(cluster_id)
        .execute(&world.pool)
        .await
        .unwrap();
    }
    let (topic_id,): (i64,) = sqlx::query_as(
        "INSERT INTO topics (period_from, period_to, label, size) VALUES ('2026-12-01', '2026-12-08', 'т', 3) RETURNING topic_id",
    )
    .fetch_one(&world.pool)
    .await
    .unwrap();
    for (msg, score) in [(10, 0.2f32), (11, 0.9), (12, 0.5)] {
        sqlx::query(
            "INSERT INTO message_topics (chat_id, msg_id, topic_id, score) VALUES (1, $1, $2, $3)",
        )
        .bind(msg)
        .bind(topic_id)
        .bind(score)
        .execute(&world.pool)
        .await
        .unwrap();
    }
    let (from, to) = window();
    let cluster_members = member_ids(&world.pool, Kind::Cluster { cluster_id }, from, to, &[1])
        .await
        .unwrap();
    assert_eq!(cluster_members, vec![(1, 11), (1, 10)]);
    let topic_members = member_ids(&world.pool, Kind::Topic { topic_id }, from, to, &[1])
        .await
        .unwrap();
    assert_eq!(topic_members, vec![(1, 11), (1, 12), (1, 10)]);
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn a_digest_keeps_to_top_n_and_to_the_quota_per_chat() {
    let world = world().await;
    add_chat(&world.pool, 1, Some("pubone"), false).await;
    add_chat(&world.pool, 2, Some("pubtwo"), false).await;
    for n in 0..8 {
        add_thread(
            &world.pool,
            1,
            100 + n * 10,
            &["обсуждение номер раз", "ответ номер два", "ответ номер три"],
        )
        .await;
    }
    for n in 0..2 {
        add_thread(
            &world.pool,
            2,
            500 + n * 10,
            &["обсуждение другого чата", "ответ в другом чате"],
        )
        .await;
    }
    mock_item(
        &world.llm,
        json!({"title": "З", "body": "Т", "links": [], "rubric": "Главное"}),
    )
    .await;
    mock_editorial(
        &world.llm,
        json!({"title": "Д", "order": [], "rubrics": {}}),
    )
    .await;

    let id = build(&world.deps, &job(), &new_event_id()).await.unwrap();

    let items = digest_items(&world.pool, id).await;
    let mut per_chat: BTreeMap<i64, usize> = BTreeMap::new();
    for item in &items {
        *per_chat
            .entry(item["chat_ids"][0].as_i64().unwrap())
            .or_default() += 1;
    }
    assert_eq!(per_chat, BTreeMap::from([(1, 3), (2, 2)]));
    assert!(items.len() <= world.deps.config.digest.top_n);
    let numbers: Vec<u64> = items.iter().map(|i| i["no"].as_u64().unwrap()).collect();
    assert_eq!(numbers, (1..=items.len() as u64).collect::<Vec<_>>());
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn the_embeddings_make_selection_prefer_a_different_topic_over_a_near_copy() {
    let mut world = world().await;
    world.deps.config.digest.top_n = 2;
    world.deps.config.digest.mmr_lambda = 0.5;
    add_chat(&world.pool, 1, Some("pubone"), false).await;
    let texts = [
        "обсуждение",
        "ответ",
        "ещё ответ",
        "и ещё",
        "снова",
        "опять",
    ];
    add_thread(&world.pool, 1, 100, &texts).await;
    add_thread(&world.pool, 1, 200, &texts[..5]).await;
    add_thread(&world.pool, 1, 300, &texts[..3]).await;
    for (first, count, axis) in [(100, 6, 0usize), (200, 5, 0), (300, 3, 1)] {
        for offset in 0..count {
            add_embedding(
                &world.pool,
                1,
                first + offset,
                &[(axis, 1.0), (20 + offset as usize, 0.01)],
            )
            .await;
        }
    }
    mock_item(
        &world.llm,
        json!({"title": "З", "body": "Т", "links": [], "rubric": "Главное"}),
    )
    .await;
    mock_editorial(
        &world.llm,
        json!({"title": "Д", "order": [], "rubrics": {}}),
    )
    .await;

    let id = build(&world.deps, &job(), &new_event_id()).await.unwrap();

    let mut chosen: Vec<String> = digest_items(&world.pool, id)
        .await
        .iter()
        .map(|i| i["item_id"].as_str().unwrap().to_string())
        .collect();
    chosen.sort();
    assert_eq!(chosen, vec!["1:100".to_string(), "1:300".to_string()]);
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn a_draft_is_announced_with_its_digest_and_a_rewrite_announces_it_again() {
    let world = world().await;
    add_chat(&world.pool, 1, Some("pubone"), false).await;
    add_thread(&world.pool, 1, 100, &["обсуждение", "ответ", "ещё ответ"]).await;
    mock_item(
        &world.llm,
        json!({"title": "З", "body": "Т", "links": [], "rubric": "Главное"}),
    )
    .await;
    mock_editorial(
        &world.llm,
        json!({"title": "Д", "order": [1], "rubrics": {}}),
    )
    .await;

    let id = build(&world.deps, &job(), &new_event_id()).await.unwrap();
    let first = last_envelope(&world, "DIGEST", "digest.draft").await;
    assert_eq!(first["type"], "digest.draft");
    assert_eq!(first["source"], "digest-test");
    assert_eq!(first["payload"]["digest_id"], id);
    assert_eq!(first["payload"]["status"], "draft");
    assert_eq!(first["payload"]["target"], "@channel");
    assert!(
        first["payload"]["period_from"]
            .as_str()
            .unwrap()
            .starts_with("2026-12-01T00:00:00")
    );
    assert!(
        first["payload"]["period_to"]
            .as_str()
            .unwrap()
            .starts_with("2026-12-08T00:00:00")
    );
    assert!(first["payload"]["publish_at"].is_null());

    rewrite(
        &world.deps,
        &DigestRewriteJob {
            digest_id: id,
            item_no: Some(1),
            instructions: None,
            requested_by: "test".to_string(),
        },
    )
    .await
    .unwrap();
    let second = last_envelope(&world, "DIGEST", "digest.draft").await;
    assert_eq!(second["payload"]["digest_id"], id);
    assert_ne!(second["id"], first["id"]);
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn a_failed_build_raises_an_alert_with_the_digest_and_no_message_text() {
    let world = world().await;
    add_chat(&world.pool, 1, Some("pubone"), false).await;
    add_thread(
        &world.pool,
        1,
        100,
        &["секретное обсуждение банков", "ответ", "ещё ответ"],
    )
    .await;
    wiremock::Mock::given(wiremock::matchers::method("POST"))
        .respond_with(wiremock::ResponseTemplate::new(500))
        .mount(&world.llm)
        .await;

    build(&world.deps, &job(), &new_event_id())
        .await
        .unwrap_err();

    let alert = last_envelope(&world, "ALERT", "evt.alert.warning").await;
    assert_eq!(alert["payload"]["code"], "digest_failed");
    assert_eq!(alert["payload"]["level"], "warning");
    assert_eq!(alert["payload"]["service"], "digest-test");
    assert_eq!(alert["payload"]["details"]["digest_id"], 1);
    assert_eq!(alert["payload"]["details"]["transient"], true);
    let dump = alert.to_string();
    assert!(!dump.contains("секретное") && !dump.contains("банк"));
}

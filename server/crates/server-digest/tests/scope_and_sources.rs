mod support;

use knowledge_core::hot::Features;
use serde_json::json;
use server_digest::hot_source::{self, Kind};
use server_digest::scope;
use support::*;

#[tokio::test]
#[ignore = "needs Docker"]
async fn the_scope_is_the_given_chats_plus_tagged_ones_and_only_enabled_chats() {
    let world = world().await;
    for chat in [1, 2, 3, 4] {
        add_chat(&world.pool, chat, None, false).await;
    }
    sqlx::query("UPDATE chats SET tags = ARRAY['bank'] WHERE chat_id = 2")
        .execute(&world.pool)
        .await
        .unwrap();
    sqlx::query("UPDATE chats SET enabled = false WHERE chat_id = 4")
        .execute(&world.pool)
        .await
        .unwrap();

    let mut everything = job();
    assert_eq!(
        scope::resolve(&world.pool, &everything).await.unwrap(),
        vec![1, 2, 3]
    );

    everything.chat_ids = vec![1, 4];
    everything.chat_tags = vec!["bank".to_string()];
    assert_eq!(
        scope::resolve(&world.pool, &everything).await.unwrap(),
        vec![1, 2]
    );

    everything.chat_ids = vec![];
    everything.chat_tags = vec!["nobody".to_string()];
    assert!(scope::resolve(&world.pool, &everything).await.is_err());
}

async fn store_hot_item(pool: &sqlx::PgPool, from: &str, to: &str, chat_ids: &[i64], score: f64) {
    sqlx::query(
        "INSERT INTO hot_items (period_from, period_to, item_type, item_id, score, features) VALUES ($1, $2, 'thread', '1:101', $3, $4)",
    )
    .bind(server_db::to_db(at(from)))
    .bind(server_db::to_db(at(to)))
    .bind(score)
    .bind(json!({"features": Features { msgs: 3.0, ..Features::default() }, "chat_ids": chat_ids, "members": [], "label": null, "terms": []}))
    .execute(pool)
    .await
    .unwrap();
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn stored_hot_items_within_the_tolerance_are_used_and_restricted_to_the_scope() {
    let world = world().await;
    add_chat(&world.pool, 1, None, false).await;
    add_chat(&world.pool, 2, None, false).await;
    store_hot_item(
        &world.pool,
        "2026-12-01T03:00:00Z",
        "2026-12-07T21:00:00Z",
        &[1, 2],
        99.0,
    )
    .await;

    let found = hot_source::load(
        &world.pool,
        &world.deps.config,
        at("2026-12-01T00:00:00Z"),
        at("2026-12-08T00:00:00Z"),
        &[1],
    )
    .await
    .unwrap();

    assert_eq!(found.len(), 1);
    assert_eq!(found[0].score, 99.0);
    assert_eq!(
        found[0].kind,
        Kind::Thread {
            chat_id: 1,
            thread_id: 101
        }
    );
    assert_eq!(found[0].chat_ids, vec![1]);
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn hot_items_of_another_period_are_not_used_and_the_candidates_are_computed() {
    let world = world().await;
    add_chat(&world.pool, 1, None, false).await;
    add_thread(&world.pool, 1, 101, &["раз", "два", "три"]).await;
    store_hot_item(
        &world.pool,
        "2026-11-20T00:00:00Z",
        "2026-11-27T00:00:00Z",
        &[1],
        99.0,
    )
    .await;

    let found = hot_source::load(
        &world.pool,
        &world.deps.config,
        at("2026-12-01T00:00:00Z"),
        at("2026-12-08T00:00:00Z"),
        &[1],
    )
    .await
    .unwrap();

    assert_eq!(found.len(), 1);
    assert_ne!(found[0].score, 99.0);
    assert!(found[0].score > 0.0);
    assert_eq!(found[0].features.msgs, 3.0);
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn fitted_weights_override_the_configured_ones() {
    let world = world().await;
    let (defaults, _) = hot_source::weights(&world.pool, &world.deps.config)
        .await
        .unwrap();
    assert_eq!(defaults.msgs, 1.0);
    let mut fitted = defaults;
    fitted.msgs = 7.0;
    server_db::settings::set(
        &world.pool,
        server_db::settings::keys::HOT_WEIGHTS_FITTED,
        &fitted,
    )
    .await
    .unwrap();
    let (weights, _) = hot_source::weights(&world.pool, &world.deps.config)
        .await
        .unwrap();
    assert_eq!(weights.msgs, 7.0);
}

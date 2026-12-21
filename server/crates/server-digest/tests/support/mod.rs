#![allow(dead_code)]

use std::sync::Arc;
use std::time::Duration;

use jiff::Timestamp;
use jiff::tz::TimeZone;
use serde_json::{Value, json};
use server_common::SecretString;
use server_common::bus::Bus;
use server_common::config::ServerConfig;
use server_common::env::NatsEnv;
use server_common::events::DigestBuildJob;
use server_common::llm::LlmClient;
use server_db::chats::PgLocalOnly;
use server_digest::DigestDeps;
use sqlx::PgPool;
use sqlx::postgres::PgPoolOptions;
use testcontainers::core::{IntoContainerPort, WaitFor};
use testcontainers::runners::AsyncRunner;
use testcontainers::{ContainerAsync, GenericImage, ImageExt};
use wiremock::matchers::{body_string_contains, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

pub(crate) struct World {
    pub pool: PgPool,
    pub deps: DigestDeps,
    pub llm: MockServer,
    _postgres: ContainerAsync<GenericImage>,
    _nats: ContainerAsync<GenericImage>,
}

pub(crate) fn at(text: &str) -> Timestamp {
    text.parse().expect("a timestamp")
}

pub(crate) async fn world() -> World {
    world_on(true).await
}

pub(crate) async fn world_on(local_model: bool) -> World {
    let postgres = GenericImage::new("pgvector/pgvector", "pg17")
        .with_exposed_port(5432.tcp())
        .with_wait_for(WaitFor::message_on_stderr(
            "database system is ready to accept connections",
        ))
        .with_env_var("POSTGRES_PASSWORD", "postgres")
        .start()
        .await
        .expect("Postgres starts");
    let port = postgres.get_host_port_ipv4(5432).await.expect("a port");
    let url = format!("postgres://postgres:postgres@127.0.0.1:{port}/postgres");
    let mut pool = None;
    for _ in 0..60 {
        if let Ok(connected) = PgPoolOptions::new().max_connections(8).connect(&url).await {
            pool = Some(connected);
            break;
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    let pool = pool.expect("Postgres accepts connections");
    server_db::MIGRATOR.run(&pool).await.expect("migrations");

    let nats = GenericImage::new("nats", "2.11")
        .with_exposed_port(4222.tcp())
        .with_wait_for(WaitFor::message_on_stderr("Server is ready"))
        .with_cmd(["-js"])
        .start()
        .await
        .expect("NATS starts");
    let nats_port = nats.get_host_port_ipv4(4222).await.expect("a port");
    let env = NatsEnv {
        url: format!("nats://127.0.0.1:{nats_port}"),
        user: None,
        password: None,
    };
    let bus = Bus::connect(&env, "digest-test").await.expect("the bus");
    bus.ensure_streams().await.expect("streams");

    let llm = MockServer::start().await;
    let client = LlmClient::new(
        &llm.uri(),
        SecretString::new("test-key"),
        Duration::from_secs(10),
    )
    .expect("a client");
    let deps = DigestDeps {
        pool: pool.clone(),
        bus,
        llm: client,
        lookup: Arc::new(PgLocalOnly(pool.clone())),
        config: ServerConfig::default(),
        zone: TimeZone::UTC,
        local_model,
    };
    World {
        pool,
        deps,
        llm,
        _postgres: postgres,
        _nats: nats,
    }
}

pub(crate) fn job() -> DigestBuildJob {
    DigestBuildJob {
        period_from: at("2026-12-01T00:00:00Z"),
        period_to: at("2026-12-08T00:00:00Z"),
        target: "@channel".to_string(),
        chat_tags: Vec::new(),
        chat_ids: Vec::new(),
        style: None,
        requested_by: "test".to_string(),
        schedule: None,
    }
}

pub(crate) async fn add_chat(
    pool: &PgPool,
    chat_id: i64,
    username: Option<&str>,
    local_only: bool,
) {
    sqlx::query(
        "INSERT INTO chats (chat_id, title, username, local_only) VALUES ($1, 'test', $2, $3)",
    )
    .bind(chat_id)
    .bind(username)
    .bind(local_only)
    .execute(pool)
    .await
    .expect("a chat");
}

/// A discussion of `texts` in one chat: the messages, the `threads` row and `thread_id`s.
pub(crate) async fn add_thread(pool: &PgPool, chat_id: i64, first_msg: i64, texts: &[&str]) {
    sqlx::query("SELECT hd_ensure_month_partition($1)")
        .bind(server_db::to_db(at("2026-12-03T10:00:00Z")))
        .execute(pool)
        .await
        .expect("a partition");
    for (offset, text) in texts.iter().enumerate() {
        let date = at(&format!("2026-12-03T10:{:02}:00Z", offset));
        sqlx::query(
            "INSERT INTO messages (chat_id, msg_id, date, text, sender_id, thread_id, views)
             VALUES ($1, $2, $3, $4, $5, $6, 100)",
        )
        .bind(chat_id)
        .bind(first_msg + offset as i64)
        .bind(server_db::to_db(date))
        .bind(text)
        .bind(offset as i64 + 1)
        .bind(first_msg)
        .execute(pool)
        .await
        .expect("a message");
    }
    sqlx::query(
        "INSERT INTO threads (thread_id, chat_id, root_msg_id, msg_count, authors, replies, first_at, last_at)
         VALUES ($1, $2, $1, $3, $3, 0, $4, $5)",
    )
    .bind(first_msg)
    .bind(chat_id)
    .bind(texts.len() as i32)
    .bind(server_db::to_db(at("2026-12-03T10:00:00Z")))
    .bind(server_db::to_db(at(&format!("2026-12-03T10:{:02}:00Z", texts.len() - 1))))
    .execute(pool)
    .await
    .expect("a thread");
}

pub(crate) fn completion(content: &str) -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_json(json!({
        "model": "test-model",
        "choices": [{"message": {"role": "assistant", "content": content}, "finish_reason": "stop"}],
        "usage": {"prompt_tokens": 10, "completion_tokens": 10},
    }))
}

pub(crate) const ITEM_MARK: &str = "one item of a digest";
pub(crate) const EDITOR_MARK: &str = "editor of a digest";

pub(crate) async fn mock_item(server: &MockServer, reply: Value) {
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .and(body_string_contains(ITEM_MARK))
        .respond_with(completion(&reply.to_string()))
        .mount(server)
        .await;
}

pub(crate) async fn mock_editorial(server: &MockServer, reply: Value) {
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .and(body_string_contains(EDITOR_MARK))
        .respond_with(completion(&reply.to_string()))
        .mount(server)
        .await;
}

pub(crate) async fn requests_with(server: &MockServer, mark: &str) -> Vec<Value> {
    server
        .received_requests()
        .await
        .unwrap_or_default()
        .into_iter()
        .filter_map(|request| serde_json::from_slice::<Value>(&request.body).ok())
        .filter(|body| body.to_string().contains(mark))
        .collect()
}

pub(crate) async fn digest_items(pool: &PgPool, id: i64) -> Vec<Value> {
    let items: Value = sqlx::query_scalar("SELECT items FROM digests WHERE id = $1")
        .bind(id)
        .fetch_one(pool)
        .await
        .expect("a digest");
    items.as_array().cloned().unwrap_or_default()
}

pub(crate) async fn status_of(pool: &PgPool, id: i64) -> String {
    sqlx::query_scalar("SELECT status FROM digests WHERE id = $1")
        .bind(id)
        .fetch_one(pool)
        .await
        .expect("a digest")
}

pub(crate) fn vec_literal(points: &[(usize, f32)]) -> String {
    let mut values = vec![0.0f32; 1024];
    for (index, value) in points {
        values[*index] = *value;
    }
    format!(
        "[{}]",
        values
            .iter()
            .map(|v| format!("{v}"))
            .collect::<Vec<_>>()
            .join(",")
    )
}

pub(crate) async fn add_embedding(
    pool: &PgPool,
    chat_id: i64,
    msg_id: i64,
    points: &[(usize, f32)],
) {
    sqlx::query(
        "INSERT INTO embeddings (chat_id, msg_id, kind, date, model, text_sha256, vec)
         VALUES ($1, $2, 'text', $3, 'bge-m3', 'x', $4::text::halfvec)",
    )
    .bind(chat_id)
    .bind(msg_id)
    .bind(server_db::to_db(at("2026-12-03T10:00:00Z")))
    .bind(vec_literal(points))
    .execute(pool)
    .await
    .expect("an embedding");
}

/// The newest envelope the bus holds for `subject` on `stream`.
pub(crate) async fn last_envelope(world: &World, stream: &str, subject: &str) -> Value {
    let stream = world
        .deps
        .bus
        .jetstream()
        .get_stream(stream)
        .await
        .expect("the stream");
    let message = stream
        .get_last_raw_message_by_subject(subject)
        .await
        .expect("a message on the subject");
    serde_json::from_slice(&message.payload).expect("an envelope")
}

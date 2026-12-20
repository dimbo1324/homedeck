//! Containers and doubles for the tests that need a real Postgres and a real NATS: a seeded
//! archive, a fake enricher on `rpc.embed`, and a wiremock server standing in for LiteLLM.

#![allow(dead_code, unreachable_pub)]

use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures::StreamExt;
use serde_json::{Value, json};
use server_common::SecretString;
use server_common::bus::Bus;
use server_common::config::ServerConfig;
use server_common::env::NatsEnv;
use server_common::events::EmbedReply;
use server_common::llm::LlmClient;
use server_common::subjects;
use server_db::chats::PgLocalOnly;
use server_tools::privacy::Aliases;
use server_tools::{ToolContext, ToolEnv, ToolRegistry, default_registry};
use sqlx::PgPool;
use sqlx::postgres::PgPoolOptions;
use testcontainers::core::{IntoContainerPort, WaitFor};
use testcontainers::runners::AsyncRunner;
use testcontainers::{ContainerAsync, GenericImage, ImageExt};
use wiremock::{MockServer, ResponseTemplate};

pub struct World {
    pub env: Arc<ToolEnv>,
    pub registry: Arc<ToolRegistry>,
    pub pool: PgPool,
    pub bus: Bus,
    pub llm: MockServer,
    _postgres: ContainerAsync<GenericImage>,
    _nats: ContainerAsync<GenericImage>,
}

impl World {
    pub fn ctx(&self) -> ToolContext {
        ToolContext::new(
            self.env.clone(),
            "test",
            "agent",
            Arc::new(Mutex::new(Aliases::default())),
        )
    }

    /// The `model` of every request LiteLLM received, in order.
    pub async fn models_asked(&self) -> Vec<String> {
        self.requests()
            .await
            .iter()
            .map(|body| body["model"].as_str().unwrap_or("").to_string())
            .collect()
    }

    pub async fn requests(&self) -> Vec<Value> {
        self.llm
            .received_requests()
            .await
            .unwrap()
            .iter()
            .map(|request| request.body_json::<Value>().unwrap())
            .collect()
    }
}

pub fn unit_vector(index: usize) -> Vec<f32> {
    let mut vector = vec![0.0f32; 1024];
    vector[index] = 1.0;
    vector
}

pub fn text_answer(text: &str) -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_json(json!({
        "model": "test-model",
        "choices": [{ "message": { "role": "assistant", "content": text }, "finish_reason": "stop" }],
        "usage": { "prompt_tokens": 10, "completion_tokens": 5 }
    }))
}

pub fn tool_answer(call_id: &str, name: &str, arguments: Value) -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_json(json!({
        "model": "test-model",
        "choices": [{
            "message": { "role": "assistant", "content": null, "tool_calls": [{
                "id": call_id, "type": "function",
                "function": { "name": name, "arguments": arguments.to_string() }
            }] },
            "finish_reason": "tool_calls"
        }]
    }))
}

async fn postgres() -> (PgPool, ContainerAsync<GenericImage>) {
    let container = GenericImage::new("pgvector/pgvector", "pg17")
        .with_exposed_port(5432.tcp())
        .with_wait_for(WaitFor::message_on_stderr(
            "database system is ready to accept connections",
        ))
        .with_env_var("POSTGRES_PASSWORD", "postgres")
        .start()
        .await
        .expect("a Postgres container (is Docker running?)");
    let port = container
        .get_host_port_ipv4(5432)
        .await
        .expect("the mapped Postgres port");
    let url = format!("postgres://postgres:postgres@127.0.0.1:{port}/postgres");
    let mut attempts = 0;
    let pool = loop {
        match PgPoolOptions::new().max_connections(8).connect(&url).await {
            Ok(pool) => break pool,
            Err(_) if attempts < 60 => {
                attempts += 1;
                tokio::time::sleep(Duration::from_millis(500)).await;
            }
            Err(error) => panic!("Postgres did not come up: {error}"),
        }
    };
    server_db::MIGRATOR
        .run(&pool)
        .await
        .expect("the migrations apply");
    (pool, container)
}

async fn nats() -> (Bus, ContainerAsync<GenericImage>) {
    let container = GenericImage::new("nats", "2.11")
        .with_exposed_port(4222.tcp())
        .with_wait_for(WaitFor::message_on_stderr("Server is ready"))
        .with_cmd(["-js"])
        .start()
        .await
        .expect("a NATS container (is Docker running?)");
    let port = container
        .get_host_port_ipv4(4222)
        .await
        .expect("the mapped NATS port");
    let env = NatsEnv {
        url: format!("nats://127.0.0.1:{port}"),
        user: None,
        password: None,
    };
    let bus = Bus::connect(&env, "test").await.expect("connect to NATS");
    bus.ensure_streams().await.expect("create the streams");
    (bus, container)
}

async fn fake_embedder(bus: &Bus) {
    let client = bus.client().clone();
    let mut subscription = client.subscribe(subjects::RPC_EMBED).await.unwrap();
    client.flush().await.unwrap();
    tokio::spawn(async move {
        while let Some(message) = subscription.next().await {
            let Some(reply) = message.reply else { continue };
            let body = serde_json::to_vec(&EmbedReply {
                model: "test".to_string(),
                dim: 1024,
                vectors: vec![unit_vector(0)],
                error: None,
            })
            .unwrap();
            let _ = client.publish(reply, body.into()).await;
        }
    });
}

/// Chat 1 is public (`@uy_bancos`), chat 3 is `local_only`; one message in each, and the page
/// `https://x.example/a` (with its summary already written) is linked from both.
pub async fn start() -> World {
    let (pool, postgres) = postgres().await;
    let (bus, nats) = nats().await;
    fake_embedder(&bus).await;
    seed(&pool).await;
    let llm = MockServer::start().await;
    let env = Arc::new(ToolEnv {
        pool: pool.clone(),
        bus: bus.clone(),
        valkey: None,
        llm: LlmClient::new(&llm.uri(), SecretString::new("k"), Duration::from_secs(10)).unwrap(),
        lookup: Arc::new(PgLocalOnly(pool.clone())),
        config: ServerConfig::default(),
        zone: ServerConfig::default().timezone(),
    });
    World {
        env,
        registry: Arc::new(default_registry()),
        pool,
        bus,
        llm,
        _postgres: postgres,
        _nats: nats,
    }
}

async fn seed(pool: &PgPool) {
    server_db::partitions::ensure(pool, "2026-12-15T00:00:00Z".parse().unwrap())
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO chats (chat_id, title, username, kind, local_only, message_count) VALUES
         (1, 'Bancos UY', 'uy_bancos', 'supergroup', false, 1),
         (3, 'Privado', NULL, 'group', true, 1)",
    )
    .execute(pool)
    .await
    .unwrap();
    for (chat_id, msg_id, date, text) in [
        (
            1i64,
            1i64,
            "2026-12-10T10:00:00Z",
            "El banco central subió la tasa de interés hoy",
        ),
        (
            3,
            1,
            "2026-12-14T10:00:00Z",
            "secreto de la tasa de interés",
        ),
    ] {
        sqlx::query(
            "INSERT INTO messages (chat_id, msg_id, date, text, lang, tsv, sender_id)
             VALUES ($1, $2, $3::timestamptz, $4, 'es', hd_message_tsv('es', $4, NULL), 100)",
        )
        .bind(chat_id)
        .bind(msg_id)
        .bind(date)
        .bind(text)
        .execute(pool)
        .await
        .unwrap();
    }
    let url = knowledge_core::urls::normalize("https://x.example/a").unwrap();
    let hash = knowledge_core::urls::url_hash(&url);
    sqlx::query(
        "INSERT INTO links (url_hash, url, domain, status, title, text, summary)
         VALUES ($1, $2, 'x.example', 'ok', 'Oferta', 'texto de la página', 'Resumen ya hecho')",
    )
    .bind(&hash)
    .bind(&url)
    .execute(pool)
    .await
    .unwrap();
    for (chat_id, msg_id) in [(1i64, 1i64), (3, 1)] {
        sqlx::query("INSERT INTO message_links (chat_id, msg_id, url_hash, date) VALUES ($1, $2, $3, now())")
            .bind(chat_id)
            .bind(msg_id)
            .bind(&hash)
            .execute(pool)
            .await
            .unwrap();
    }
}

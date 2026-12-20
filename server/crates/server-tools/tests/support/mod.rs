#![allow(dead_code, unreachable_pub)]

use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures::StreamExt;
use serde_json::Value;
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

pub struct World {
    pub env: Arc<ToolEnv>,
    pub registry: ToolRegistry,
    pub pool: PgPool,
    pub bus: Bus,
    _postgres: ContainerAsync<GenericImage>,
    _nats: ContainerAsync<GenericImage>,
}

impl World {
    pub fn ctx(&self) -> ToolContext {
        ToolContext::new(
            self.env.clone(),
            "test",
            "api",
            Arc::new(Mutex::new(Aliases::default())),
        )
    }

    pub async fn call(&self, tool: &str, args: Value) -> Value {
        self.registry
            .call(&self.ctx(), tool, args)
            .await
            .unwrap()
            .value
    }

    pub async fn call_as(&self, ctx: &ToolContext, tool: &str, args: Value) -> Value {
        self.registry.call(ctx, tool, args).await.unwrap().value
    }
}

pub fn unit_vector(index: usize) -> Vec<f32> {
    let mut vector = vec![0.0f32; 1024];
    vector[index] = 1.0;
    vector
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

/// Answers `rpc.embed` with the first unit vector, whatever the text.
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

/// A seeded archive in a real Postgres with a real NATS; `embedder` says whether the
/// enricher answers.
pub async fn start(embedder: bool) -> World {
    let (pool, postgres) = postgres().await;
    let (bus, nats) = nats().await;
    if embedder {
        fake_embedder(&bus).await;
    }
    seed(&pool).await;
    let env = Arc::new(ToolEnv {
        pool: pool.clone(),
        bus: bus.clone(),
        valkey: None,
        llm: LlmClient::new(
            "http://127.0.0.1:9",
            SecretString::new("k"),
            Duration::from_secs(2),
        )
        .unwrap(),
        lookup: Arc::new(PgLocalOnly(pool.clone())),
        config: ServerConfig::default(),
        zone: ServerConfig::default().timezone(),
    });
    World {
        env,
        registry: default_registry(),
        pool,
        bus,
        _postgres: postgres,
        _nats: nats,
    }
}

struct Seed {
    chat_id: i64,
    msg_id: i64,
    date: &'static str,
    text: &'static str,
    sender: i64,
    reply_to: Option<i64>,
    urls: Option<&'static str>,
    text_hash: Option<i64>,
}

const MESSAGES: [Seed; 8] = [
    Seed {
        chat_id: 1,
        msg_id: 1,
        date: "2026-12-10T10:00:00Z",
        text: "El banco central subió la tasa de interés hoy",
        sender: 100,
        reply_to: None,
        urls: None,
        text_hash: None,
    },
    Seed {
        chat_id: 1,
        msg_id: 2,
        date: "2026-12-11T10:00:00Z",
        text: "Cédula de identidad: renovación en la oficina central",
        sender: 101,
        reply_to: None,
        urls: None,
        text_hash: None,
    },
    Seed {
        chat_id: 1,
        msg_id: 3,
        date: "2026-12-12T10:00:00Z",
        text: "Oferta: vendo bicicleta en buen estado, llamar 099123456 https://x.example/a",
        sender: 100,
        reply_to: None,
        urls: Some("https://x.example/a"),
        text_hash: Some(111),
    },
    Seed {
        chat_id: 1,
        msg_id: 4,
        date: "2026-11-02T10:00:00Z",
        text: "Noticias viejas sobre la tasa de interés",
        sender: 100,
        reply_to: None,
        urls: None,
        text_hash: None,
    },
    Seed {
        chat_id: 2,
        msg_id: 1,
        date: "2026-12-12T11:00:00Z",
        text: "Oferta: vendo bicicleta en buen estado, llamar 099123456 https://x.example/a",
        sender: 102,
        reply_to: None,
        urls: Some("https://x.example/a"),
        text_hash: Some(111),
    },
    Seed {
        chat_id: 2,
        msg_id: 2,
        date: "2026-12-13T10:00:00Z",
        text: "Gracias por avisar",
        sender: 103,
        reply_to: Some(1),
        urls: None,
        text_hash: None,
    },
    Seed {
        chat_id: 2,
        msg_id: 3,
        date: "2026-12-13T11:00:00Z",
        text: "De nada, cualquier cosa me dicen",
        sender: 102,
        reply_to: Some(2),
        urls: None,
        text_hash: None,
    },
    Seed {
        chat_id: 3,
        msg_id: 1,
        date: "2026-12-14T10:00:00Z",
        text: "secreto de la tasa de interés",
        sender: 104,
        reply_to: None,
        urls: None,
        text_hash: None,
    },
];

async fn seed(pool: &PgPool) {
    for month in ["2026-11-15T00:00:00Z", "2026-12-15T00:00:00Z"] {
        server_db::partitions::ensure(pool, month.parse().unwrap())
            .await
            .unwrap();
    }
    sqlx::query(
        "INSERT INTO chats (chat_id, title, username, kind, local_only, tags, message_count) VALUES
         (1, 'Bancos UY', 'uy_bancos', 'supergroup', false, '{banks}', 4),
         (2, 'Casa', NULL, 'group', false, '{}', 3),
         (3, 'Privado', NULL, 'group', true, '{}', 1)",
    )
    .execute(pool)
    .await
    .unwrap();
    for message in &MESSAGES {
        let urls: Option<Vec<String>> = message.urls.map(|url| vec![url.to_string()]);
        sqlx::query(
            "INSERT INTO messages (chat_id, msg_id, date, text, lang, tsv, sender_id, reply_to, urls, text_hash)
             VALUES ($1, $2, $3::timestamptz, $4, 'es', hd_message_tsv('es', $4, NULL), $5, $6, $7, $8)",
        )
        .bind(message.chat_id)
        .bind(message.msg_id)
        .bind(message.date)
        .bind(message.text)
        .bind(message.sender)
        .bind(message.reply_to)
        .bind(urls)
        .bind(message.text_hash)
        .execute(pool)
        .await
        .unwrap();
    }
    for (chat_id, msg_id, date, axis) in [
        (1i64, 2i64, "2026-12-11T10:00:00Z", 0usize),
        (1, 1, "2026-12-10T10:00:00Z", 1),
        (2, 2, "2026-12-13T10:00:00Z", 2),
    ] {
        sqlx::query(
            "INSERT INTO embeddings (chat_id, msg_id, kind, date, model, text_sha256, vec)
             VALUES ($1, $2, 'text', $3::timestamptz, 'test', 'x', $4)",
        )
        .bind(chat_id)
        .bind(msg_id)
        .bind(date)
        .bind(server_db::vector::to_half(&unit_vector(axis)).unwrap())
        .execute(pool)
        .await
        .unwrap();
    }
    sqlx::query(
        "INSERT INTO chat_daily (day, chat_id, messages, authors, replies) VALUES
         ('2026-12-10', 1, 3, 2, 0), ('2026-12-11', 1, 5, 3, 1), ('2026-12-11', 2, 2, 1, 0)",
    )
    .execute(pool)
    .await
    .unwrap();
}

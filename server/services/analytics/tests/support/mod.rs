#![allow(dead_code)]

use std::future::Future;
use std::time::Duration;

use analytics_service::messages::{self, MessageRow};
use jiff::Timestamp;
use sqlx::PgPool;
use sqlx::postgres::PgPoolOptions;
use testcontainers::core::{IntoContainerPort, WaitFor};
use testcontainers::runners::AsyncRunner;
use testcontainers::{ContainerAsync, GenericImage, ImageExt};

pub(crate) struct TestDb {
    pub pool: PgPool,
    _container: ContainerAsync<GenericImage>,
}

pub(crate) struct TestNats {
    pub url: String,
    _container: ContainerAsync<GenericImage>,
}

pub(crate) async fn database() -> TestDb {
    let container = GenericImage::new("pgvector/pgvector", "pg17")
        .with_exposed_port(5432.tcp())
        .with_wait_for(WaitFor::message_on_stderr(
            "database system is ready to accept connections",
        ))
        .with_env_var("POSTGRES_PASSWORD", "postgres")
        .start()
        .await
        .expect("the Postgres container starts");
    let port = container
        .get_host_port_ipv4(5432)
        .await
        .expect("a mapped port");
    let url = format!("postgres://postgres:postgres@127.0.0.1:{port}/postgres");
    let mut last = None;
    for _ in 0..60 {
        match PgPoolOptions::new().max_connections(8).connect(&url).await {
            Ok(pool) => {
                server_db::MIGRATOR
                    .run(&pool)
                    .await
                    .expect("the migrations apply");
                return TestDb {
                    pool,
                    _container: container,
                };
            }
            Err(error) => {
                last = Some(error);
                tokio::time::sleep(Duration::from_millis(500)).await;
            }
        }
    }
    panic!("Postgres never accepted a connection: {last:?}");
}

pub(crate) async fn nats() -> TestNats {
    let container = GenericImage::new("nats", "2.11")
        .with_exposed_port(4222.tcp())
        .with_wait_for(WaitFor::message_on_stderr("Server is ready"))
        .with_cmd(["-js"])
        .start()
        .await
        .expect("the NATS container starts");
    let port = container
        .get_host_port_ipv4(4222)
        .await
        .expect("a mapped port");
    TestNats {
        url: format!("nats://127.0.0.1:{port}"),
        _container: container,
    }
}

pub(crate) fn at(text: &str) -> Timestamp {
    text.parse().expect("a timestamp")
}

pub(crate) async fn add_chat(
    pool: &PgPool,
    chat_id: i64,
    username: Option<&str>,
    local_only: bool,
) {
    sqlx::query("INSERT INTO chats (chat_id, title, username, local_only) VALUES ($1, 'test', $2, $3) ON CONFLICT DO NOTHING")
        .bind(chat_id)
        .bind(username)
        .bind(local_only)
        .execute(pool)
        .await
        .expect("a chat row");
}

#[derive(Clone)]
pub(crate) struct NewMessage {
    pub chat_id: i64,
    pub msg_id: i64,
    pub date: Timestamp,
    pub text: Option<String>,
    pub sender_id: Option<i64>,
    pub reply_to: Option<i64>,
    pub topic_id: Option<i64>,
    pub service: Option<String>,
    pub views: i32,
}

impl NewMessage {
    pub(crate) fn new(chat_id: i64, msg_id: i64, date: &str) -> Self {
        Self {
            chat_id,
            msg_id,
            date: at(date),
            text: None,
            sender_id: Some(1),
            reply_to: None,
            topic_id: None,
            service: None,
            views: 0,
        }
    }

    pub(crate) fn text(mut self, text: &str) -> Self {
        self.text = Some(text.to_string());
        self
    }

    pub(crate) fn sender(mut self, sender: i64) -> Self {
        self.sender_id = Some(sender);
        self
    }

    pub(crate) fn reply_to(mut self, parent: i64) -> Self {
        self.reply_to = Some(parent);
        self
    }

    pub(crate) fn topic(mut self, topic: i64) -> Self {
        self.topic_id = Some(topic);
        self
    }

    pub(crate) fn service(mut self) -> Self {
        self.service = Some("join".to_string());
        self
    }

    pub(crate) fn views(mut self, views: i32) -> Self {
        self.views = views;
        self
    }
}

pub(crate) async fn add_message(pool: &PgPool, message: &NewMessage) -> MessageRow {
    sqlx::query("SELECT hd_ensure_month_partition($1)")
        .bind(server_db::to_db(message.date))
        .execute(pool)
        .await
        .expect("a partition");
    sqlx::query(
        "INSERT INTO messages (chat_id, msg_id, date, text, sender_id, reply_to, topic_id, service, views)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)
         ON CONFLICT DO NOTHING",
    )
    .bind(message.chat_id)
    .bind(message.msg_id)
    .bind(server_db::to_db(message.date))
    .bind(&message.text)
    .bind(message.sender_id)
    .bind(message.reply_to)
    .bind(message.topic_id)
    .bind(&message.service)
    .bind(message.views)
    .execute(pool)
    .await
    .expect("a message row");
    fetch(pool, message).await
}

pub(crate) async fn fetch(pool: &PgPool, message: &NewMessage) -> MessageRow {
    messages::fetch(pool, message.chat_id, message.msg_id, Some(message.date))
        .await
        .expect("a query")
        .expect("the message exists")
}

pub(crate) async fn count(pool: &PgPool, sql: &'static str) -> i64 {
    sqlx::query_scalar(sql)
        .fetch_one(pool)
        .await
        .expect("a count")
}

pub(crate) async fn eventually<F, Fut>(what: &str, check: F)
where
    F: Fn() -> Fut,
    Fut: Future<Output = bool>,
{
    for _ in 0..120 {
        if check().await {
            return;
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    panic!("timed out waiting for {what}");
}

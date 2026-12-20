#![allow(dead_code, unreachable_pub)]

use std::time::Duration;

use sqlx::PgPool;
use sqlx::postgres::PgPoolOptions;
use testcontainers::core::{IntoContainerPort, WaitFor};
use testcontainers::runners::AsyncRunner;
use testcontainers::{ContainerAsync, GenericImage, ImageExt};

pub struct Db {
    pub pool: PgPool,
    _container: ContainerAsync<GenericImage>,
}

/// A fresh `pgvector/pgvector:pg17` with every migration applied. Each test gets its own
/// container, so nothing depends on test order.
pub async fn start() -> Db {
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
        match PgPoolOptions::new().max_connections(5).connect(&url).await {
            Ok(pool) => break pool,
            Err(error) if attempts < 60 => {
                attempts += 1;
                let _ = error;
                tokio::time::sleep(Duration::from_millis(500)).await;
            }
            Err(error) => panic!("Postgres did not come up: {error}"),
        }
    };
    server_db::MIGRATOR
        .run(&pool)
        .await
        .expect("the migrations apply");
    Db {
        pool,
        _container: container,
    }
}

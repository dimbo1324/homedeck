#![allow(dead_code, unreachable_pub)]

use std::time::Duration;

use server_common::bus::Bus;
use server_common::env::NatsEnv;
use testcontainers::core::{IntoContainerPort, WaitFor};
use testcontainers::runners::AsyncRunner;
use testcontainers::{ContainerAsync, GenericImage, ImageExt};

pub struct Nats {
    pub bus: Bus,
    _container: ContainerAsync<GenericImage>,
}

/// A NATS server with JetStream in a container, the streams and the locks bucket created, and
/// a connected bus. The container lives as long as the returned value.
pub async fn start() -> Nats {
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
    Nats {
        bus,
        _container: container,
    }
}

pub async fn eventually<F: FnMut() -> bool>(timeout: Duration, mut condition: F) -> bool {
    let deadline = tokio::time::Instant::now() + timeout;
    loop {
        if condition() {
            return true;
        }
        if tokio::time::Instant::now() >= deadline {
            return false;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

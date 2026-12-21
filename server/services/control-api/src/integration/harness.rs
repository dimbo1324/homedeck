use std::collections::HashMap;
use std::sync::atomic::AtomicI64;
use std::sync::{Arc, Mutex as StdMutex};
use std::time::{Duration, Instant};

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{Method, Request, StatusCode};
use futures::StreamExt;
use serde_json::Value;
use server_common::bus::Bus;
use server_common::config::ServerConfig;
use server_common::ctl::{CollectorReply, CollectorRequest};
use server_common::env::{DataPaths, NatsEnv, PostgresEnv, ServiceEnv};
use server_common::secret::SecretString;
use server_db::PgPool;
use testcontainers::ImageExt;
use testcontainers::core::ContainerAsync;
use testcontainers::runners::AsyncRunner;
use testcontainers_modules::nats::Nats;
use testcontainers_modules::postgres::Postgres;
use tokio::sync::{Mutex, RwLock};
use tokio_util::sync::CancellationToken;
use tokio_util::task::TaskTracker;
use tower::ServiceExt;
use wiremock::MockServer;

use crate::backup::PgTools;
use crate::cleanup::CleanupGate;
use crate::routes;
use crate::schedules;
use crate::state::{AppState, DockerConfig, Inner, SERVICE};
use crate::storage::StorageGate;

pub(crate) const TOKEN: &str = "integration-test-token";

pub(crate) struct Options {
    pub(crate) config: ServerConfig,
    /// Other ways to start `pg_dump` and `pg_restore` than inside the Postgres container.
    pub(crate) tools: Option<PgTools>,
    pub(crate) docker_enabled: bool,
    pub(crate) litellm_url: String,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            config: ServerConfig::default(),
            tools: None,
            docker_enabled: true,
            litellm_url: String::new(),
        }
    }
}

pub(crate) struct Harness {
    pub(crate) state: AppState,
    pub(crate) router: Router,
    pub(crate) dir: tempfile::TempDir,
    pub(crate) docker: MockServer,
    _postgres: ContainerAsync<Postgres>,
    _nats: ContainerAsync<Nats>,
}

impl Harness {
    /// Starts both containers, migrates, provisions the streams, seeds the schedules and builds
    /// the real router over a state that points at them.
    pub(crate) async fn start() -> Self {
        Self::start_with(Options::default()).await
    }

    pub(crate) async fn start_with(options: Options) -> Self {
        let Options {
            config,
            tools,
            docker_enabled,
            litellm_url,
        } = options;
        let postgres = Postgres::default()
            .with_name("pgvector/pgvector")
            .with_tag("pg17")
            .start()
            .await
            .expect("a Postgres container");
        let nats = Nats::default()
            .with_tag("2.11")
            .with_cmd(["--jetstream"])
            .start()
            .await
            .expect("a NATS container");

        let pg_env = PostgresEnv {
            host: postgres.get_host().await.expect("a host").to_string(),
            port: postgres.get_host_port_ipv4(5432).await.expect("a port"),
            user: "postgres".into(),
            database: "postgres".into(),
            password: SecretString::new("postgres"),
            max_connections: 5,
        };
        let nats_env = NatsEnv {
            url: format!(
                "nats://{}:{}",
                nats.get_host().await.expect("a host"),
                nats.get_host_port_ipv4(4222).await.expect("a port")
            ),
            user: None,
            password: None,
        };
        let pool = server_db::connect(&pg_env, "control-api-test")
            .await
            .expect("a pool");
        server_db::migrate(&pool).await.expect("migrations");
        let bus = Bus::connect(&nats_env, SERVICE).await.expect("a bus");
        bus.ensure_streams().await.expect("streams");

        let dir = tempfile::tempdir().expect("a directory");
        let paths = DataPaths {
            archive: dir.path().join("archive"),
            config: dir.path().join("config"),
            exports: dir.path().join("exports"),
            backups: dir.path().join("backups"),
            models: dir.path().join("models"),
            session: dir.path().join("session"),
        };
        std::fs::create_dir_all(&paths.config).expect("a config directory");
        std::fs::create_dir_all(&paths.archive).expect("an archive directory");
        let docker = MockServer::start().await;
        let zone = config.timezone();
        let env = ServiceEnv {
            service: SERVICE.into(),
            paths,
            nats: nats_env,
            http_addr: "127.0.0.1:0".parse().expect("an address"),
            control_api_url: String::new(),
            agent_url: String::new(),
            litellm_url,
            valkey_url: String::new(),
        };
        let specs = schedules::build_specs(&config).expect("specs");
        schedules::seed(&pool, &specs, &config.owner.timezone, &zone)
            .await
            .expect("seeded");
        let state = AppState::new(Inner {
            litellm: pool.clone(),
            valkey: None,
            http: reqwest::Client::new(),
            docker: DockerConfig {
                base_url: docker.uri(),
                project: "homedeck-server".into(),
                enabled: docker_enabled,
            },
            started: Instant::now(),
            collector: RwLock::new(None),
            library_seen: Mutex::new(None),
            down_alerted: Mutex::new(HashMap::new()),
            quiet_until: AtomicI64::new(0),
            backup_lock: Mutex::new(()),
            check_lock: Mutex::new(()),
            cleanup: CleanupGate::default(),
            storage: StorageGate::default(),
            pg_tools: tools.unwrap_or_else(|| PgTools::in_container(postgres.id())),
            tasks: TaskTracker::new(),
            cancel: CancellationToken::new(),
            pool,
            bus,
            env,
            postgres: pg_env,
            config,
            zone,
            token: SecretString::new(TOKEN),
        });
        let router = routes::router(state.clone());
        Self {
            state,
            router,
            dir,
            docker,
            _postgres: postgres,
            _nats: nats,
        }
    }

    /// How many schedules the configuration makes.
    pub(crate) fn jobs(&self) -> usize {
        schedules::build_specs(&self.state.config)
            .expect("specs")
            .len()
    }

    pub(crate) fn pool(&self) -> &PgPool {
        &self.state.pool
    }

    pub(crate) async fn call(
        &self,
        method: Method,
        path: &str,
        actor: &str,
        channel: Option<&str>,
        body: Option<Value>,
    ) -> (StatusCode, Value) {
        let mut builder = Request::builder()
            .method(method)
            .uri(path)
            .header("authorization", format!("Bearer {TOKEN}"))
            .header("x-actor", actor);
        if let Some(channel) = channel {
            builder = builder.header("x-channel", channel);
        }
        let request = match body {
            Some(body) => builder
                .header("content-type", "application/json")
                .body(Body::from(body.to_string())),
            None => builder.body(Body::empty()),
        }
        .expect("a request");
        self.send(request).await
    }

    pub(crate) async fn send(&self, request: Request<Body>) -> (StatusCode, Value) {
        let response = self
            .router
            .clone()
            .oneshot(request)
            .await
            .expect("a response");
        let status = response.status();
        let bytes = to_bytes(response.into_body(), 1 << 22)
            .await
            .expect("a body");
        let value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
        (status, value)
    }

    pub(crate) async fn get(&self, path: &str) -> (StatusCode, Value) {
        self.call(Method::GET, path, "cli", Some("cli"), None).await
    }

    pub(crate) async fn post(&self, path: &str, body: Option<Value>) -> (StatusCode, Value) {
        self.call(Method::POST, path, "tg:1", Some("bot"), body)
            .await
    }

    /// The newest event on `subject` of `stream`, decoded; `None` when there is none.
    pub(crate) async fn last_event(&self, stream: &str, subject: &str) -> Option<Value> {
        let handle = self.state.bus.jetstream().get_stream(stream).await.ok()?;
        let raw = handle.get_last_raw_message_by_subject(subject).await.ok()?;
        serde_json::from_slice(&raw.payload).ok()
    }

    pub(crate) async fn count_events(&self, stream: &str, subject: &str) -> usize {
        let Ok(handle) = self.state.bus.jetstream().get_stream(stream).await else {
            return 0;
        };
        let mut count = 0;
        let mut next = 1;
        while let Ok(raw) = handle.get_first_raw_message_by_subject(subject, next).await {
            count += 1;
            next = raw.sequence + 1;
        }
        count
    }

    pub(crate) async fn audit_rows(&self) -> Vec<(String, String, String, Value, String)> {
        sqlx::query_as("SELECT actor, channel, action, params, result FROM audit_log ORDER BY id")
            .fetch_all(self.pool())
            .await
            .expect("audit rows")
    }
}

/// Polls `check` until it returns a value or ten seconds pass.
pub(crate) async fn eventually<T, F, Fut>(mut check: F) -> T
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = Option<T>>,
{
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        if let Some(value) = check().await {
            return value;
        }
        assert!(
            Instant::now() < deadline,
            "the condition was not met in time"
        );
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

pub(crate) type Script = Box<dyn Fn(&str, &CollectorRequest) -> CollectorReply + Send + Sync>;

/// A stand-in collector: answers `ctl.collector.*` from a script and records every request.
pub(crate) struct Collector {
    pub(crate) seen: Arc<StdMutex<Vec<(String, CollectorRequest)>>>,
}

impl Collector {
    pub(crate) async fn start(bus: &Bus, script: Script) -> Self {
        let seen: Arc<StdMutex<Vec<(String, CollectorRequest)>>> = Arc::default();
        let client = bus.client().clone();
        let mut subscription = client
            .subscribe("ctl.collector.>")
            .await
            .expect("a subscription");
        let record = seen.clone();
        let answers = client.clone();
        tokio::spawn(async move {
            while let Some(message) = subscription.next().await {
                let command = message
                    .subject
                    .as_str()
                    .trim_start_matches("ctl.collector.")
                    .to_string();
                let request: CollectorRequest =
                    serde_json::from_slice(&message.payload).unwrap_or_default();
                let reply = script(&command, &request);
                record.lock().expect("a lock").push((command, request));
                if let Some(to) = message.reply {
                    let bytes = serde_json::to_vec(&reply).expect("a reply");
                    answers.publish(to, bytes.into()).await.expect("published");
                }
            }
        });
        client.flush().await.expect("flushed");
        Self { seen }
    }

    pub(crate) fn requests(&self, command: &str) -> Vec<CollectorRequest> {
        self.seen
            .lock()
            .expect("a lock")
            .iter()
            .filter(|(seen, _)| seen == command)
            .map(|(_, request)| request.clone())
            .collect()
    }

    pub(crate) fn total(&self) -> usize {
        self.seen.lock().expect("a lock").len()
    }
}

pub(crate) fn always_done() -> Script {
    Box::new(|_, _| CollectorReply::Done)
}

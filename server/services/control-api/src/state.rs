use std::collections::HashMap;
use std::ops::Deref;
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};
use std::time::Instant;

use jiff::Timestamp;
use jiff::tz::TimeZone;
use redis::aio::ConnectionManager;
use serde::{Deserialize, Serialize};
use server_common::bus::Bus;
use server_common::config::ServerConfig;
use server_common::ctl::CollectorStatus;
use server_common::env::{PostgresEnv, ServiceEnv};
use server_common::secret::SecretString;
use server_db::PgPool;
use tokio::sync::{Mutex, RwLock};
use tokio_util::sync::CancellationToken;
use tokio_util::task::TaskTracker;

use crate::backup::PgTools;
use crate::cleanup::CleanupGate;
use crate::storage::StorageGate;

pub(crate) const SERVICE: &str = "control-api";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct CachedStatus {
    pub(crate) status: CollectorStatus,
    pub(crate) seen_at: Timestamp,
}

#[derive(Debug, Clone)]
pub(crate) struct DockerConfig {
    pub(crate) base_url: String,
    pub(crate) project: String,
    /// False when `DOCKER_PROXY_URL` is set to nothing: the owner's way to say there is no
    /// proxy, so the log archive is skipped instead of failing.
    pub(crate) enabled: bool,
}

pub(crate) type LibraryFingerprint = Vec<(String, String, Option<i64>)>;

pub(crate) struct Inner {
    pub(crate) pool: PgPool,
    pub(crate) litellm: PgPool,
    pub(crate) bus: Bus,
    pub(crate) env: ServiceEnv,
    pub(crate) postgres: PostgresEnv,
    pub(crate) config: ServerConfig,
    pub(crate) zone: TimeZone,
    pub(crate) token: SecretString,
    pub(crate) valkey: Option<ConnectionManager>,
    pub(crate) http: reqwest::Client,
    pub(crate) docker: DockerConfig,
    pub(crate) started: Instant,
    pub(crate) collector: RwLock<Option<CachedStatus>>,
    pub(crate) library_seen: Mutex<Option<LibraryFingerprint>>,
    pub(crate) down_alerted: Mutex<HashMap<String, bool>>,
    pub(crate) quiet_until: AtomicI64,
    pub(crate) backup_lock: Mutex<()>,
    pub(crate) check_lock: Mutex<()>,
    pub(crate) cleanup: CleanupGate,
    pub(crate) storage: StorageGate,
    pub(crate) pg_tools: PgTools,
    pub(crate) tasks: TaskTracker,
    pub(crate) cancel: CancellationToken,
}

#[derive(Clone)]
pub(crate) struct AppState(Arc<Inner>);

impl AppState {
    pub(crate) fn new(inner: Inner) -> Self {
        Self(Arc::new(inner))
    }

    /// Silences the service-down monitor for `seconds`: after a sleep every service looks
    /// silent until its next heartbeat, and a flood of alerts says nothing.
    pub(crate) fn quiet_for(&self, seconds: i64) {
        let until = Timestamp::now().as_second().saturating_add(seconds);
        self.quiet_until.fetch_max(until, Ordering::Relaxed);
    }

    pub(crate) fn is_quiet(&self) -> bool {
        Timestamp::now().as_second() < self.quiet_until.load(Ordering::Relaxed)
    }
}

impl Deref for AppState {
    type Target = Inner;

    fn deref(&self) -> &Inner {
        &self.0
    }
}

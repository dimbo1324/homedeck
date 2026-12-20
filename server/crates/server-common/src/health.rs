//! `GET /healthz` (the process is alive) and `GET /readyz` (its dependencies answer), on
//! every service (spec §9.2.6). HTTP services merge their own routes into the same router.

use std::net::SocketAddr;
use std::sync::Arc;

use async_trait::async_trait;
use axum::extract::State;
use axum::http::StatusCode;
use axum::routing::get;
use axum::{Json, Router};
use serde::Serialize;
use tokio_util::sync::CancellationToken;

use crate::error::{CommonError, Result};

/// One dependency `/readyz` asks about.
#[async_trait]
pub trait ReadinessCheck: Send + Sync {
    fn name(&self) -> &'static str;
    async fn check(&self) -> std::result::Result<(), String>;
}

/// NATS answers when its connection is up.
pub struct NatsReady(pub async_nats::Client);

#[async_trait]
impl ReadinessCheck for NatsReady {
    fn name(&self) -> &'static str {
        "nats"
    }
    async fn check(&self) -> std::result::Result<(), String> {
        match self.0.connection_state() {
            async_nats::connection::State::Connected => Ok(()),
            other => Err(format!("{other:?}")),
        }
    }
}

#[derive(Clone)]
struct Checks(Arc<Vec<Box<dyn ReadinessCheck>>>);

#[derive(Serialize)]
struct Readiness {
    ready: bool,
    checks: Vec<CheckResult>,
}

#[derive(Serialize)]
struct CheckResult {
    name: &'static str,
    ok: bool,
    error: Option<String>,
}

/// The health routes alone, to be merged into a service's own router.
pub fn router(checks: Vec<Box<dyn ReadinessCheck>>) -> Router {
    Router::new()
        .route("/healthz", get(|| async { "ok" }))
        .route("/readyz", get(readyz))
        .with_state(Checks(Arc::new(checks)))
}

async fn readyz(State(checks): State<Checks>) -> (StatusCode, Json<Readiness>) {
    let mut results = Vec::with_capacity(checks.0.len());
    for check in checks.0.iter() {
        let outcome = check.check().await;
        results.push(CheckResult {
            name: check.name(),
            ok: outcome.is_ok(),
            error: outcome.err(),
        });
    }
    let ready = results.iter().all(|result| result.ok);
    let status = if ready {
        StatusCode::OK
    } else {
        StatusCode::SERVICE_UNAVAILABLE
    };
    (
        status,
        Json(Readiness {
            ready,
            checks: results,
        }),
    )
}

/// Serves `router` until `cancel` fires, then lets in-flight requests finish. Every request
/// is logged and traced ([`crate::http::log_requests`]).
pub async fn serve(addr: SocketAddr, router: Router, cancel: CancellationToken) -> Result<()> {
    let listener = tokio::net::TcpListener::bind(addr)
        .await
        .map_err(|error| CommonError::Health(format!("bind {addr}: {error}")))?;
    tracing::info!(%addr, "HTTP listening");
    axum::serve(
        listener,
        router.layer(axum::middleware::from_fn(crate::http::log_requests)),
    )
    .with_graceful_shutdown(async move { cancel.cancelled().await })
    .await
    .map_err(|error| CommonError::Health(error.to_string()))
}

#[cfg(test)]
mod tests;

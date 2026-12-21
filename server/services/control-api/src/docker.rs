//! Container logs and restarts through docker-socket-proxy. The socket itself is never
//! mounted here; the proxy only allows these two calls.

use std::time::Duration;

use reqwest::StatusCode;

use crate::failure::ApiFailure;
use crate::state::AppState;

const TIMEOUT: Duration = Duration::from_secs(15);
const ARCHIVE_TIMEOUT: Duration = Duration::from_secs(900);
const MAX_LINE_CHARS: usize = 2000;
pub(crate) const MAX_TAIL: usize = 500;

/// Compose services whose logs may be read.
pub(crate) const LOG_SERVICES: [&str; 15] = [
    "collector",
    "indexer",
    "control-api",
    "agent",
    "analytics",
    "transcriber",
    "enricher",
    "vision",
    "linker",
    "bot",
    "litellm",
    "ollama",
    "nats",
    "valkey",
    "postgres",
];

/// Compose services that may be restarted from the bot or `hdctl`: the application, never the
/// databases, the bus, or this API itself.
pub(crate) const RESTART_SERVICES: [&str; 11] = [
    "collector",
    "indexer",
    "agent",
    "analytics",
    "transcriber",
    "enricher",
    "vision",
    "linker",
    "bot",
    "litellm",
    "ollama",
];

fn container(state: &AppState, service: &str) -> String {
    container_name(&state.docker.project, service)
}

fn container_name(project: &str, service: &str) -> String {
    format!("{project}-{service}-1")
}

pub(crate) async fn logs(
    state: &AppState,
    service: &str,
    tail: usize,
) -> Result<Vec<String>, ApiFailure> {
    if !LOG_SERVICES.contains(&service) {
        return Err(ApiFailure::not_found("no such service"));
    }
    let url = format!(
        "{}/containers/{}/logs",
        state.docker.base_url,
        container(state, service)
    );
    let response = state
        .http
        .get(url)
        .query(&[
            ("stdout", "1".to_string()),
            ("stderr", "1".to_string()),
            ("tail", tail.min(MAX_TAIL).to_string()),
        ])
        .timeout(TIMEOUT)
        .send()
        .await
        .map_err(proxy_unreachable)?;
    match response.status() {
        status if status.is_success() => {}
        StatusCode::NOT_FOUND => return Err(ApiFailure::not_found("the container does not exist")),
        status => {
            tracing::warn!(
                status = status.as_u16(),
                "the Docker proxy refused a log request"
            );
            return Err(ApiFailure::upstream("the Docker proxy refused the request"));
        }
    }
    let raw = response.bytes().await.map_err(proxy_unreachable)?;
    let text = demultiplex(&raw);
    let lines: Vec<String> = text
        .lines()
        .map(|line| line.chars().take(MAX_LINE_CHARS).collect())
        .collect();
    let skip = lines.len().saturating_sub(tail.min(MAX_TAIL));
    Ok(lines.into_iter().skip(skip).collect())
}

/// The log stream of a container between two instants, with Docker's own timestamp in front
/// of every line; `None` when the container does not exist. Not bounded by [`MAX_TAIL`]: this
/// is for the archive, which reads every line and cuts them itself.
pub(crate) async fn log_stream(
    state: &AppState,
    service: &str,
    since: Option<i64>,
    until: i64,
) -> Result<Option<reqwest::Response>, ApiFailure> {
    if !LOG_SERVICES.contains(&service) {
        return Err(ApiFailure::not_found("no such service"));
    }
    let url = format!(
        "{}/containers/{}/logs",
        state.docker.base_url,
        container(state, service)
    );
    let mut query = vec![
        ("stdout", "1".to_string()),
        ("stderr", "1".to_string()),
        ("timestamps", "1".to_string()),
        ("until", until.to_string()),
    ];
    if let Some(since) = since {
        query.push(("since", since.to_string()));
    }
    let response = state
        .http
        .get(url)
        .query(&query)
        .timeout(ARCHIVE_TIMEOUT)
        .send()
        .await
        .map_err(proxy_unreachable)?;
    match response.status() {
        status if status.is_success() => Ok(Some(response)),
        StatusCode::NOT_FOUND => Ok(None),
        status => {
            tracing::warn!(
                status = status.as_u16(),
                "the Docker proxy refused a log request"
            );
            Err(ApiFailure::upstream("the Docker proxy refused the request"))
        }
    }
}

pub(crate) async fn restart(state: &AppState, service: &str) -> Result<(), ApiFailure> {
    if !RESTART_SERVICES.contains(&service) {
        return Err(ApiFailure::forbidden(
            "that service cannot be restarted from here",
        ));
    }
    let url = format!(
        "{}/containers/{}/restart",
        state.docker.base_url,
        container(state, service)
    );
    let response = state
        .http
        .post(url)
        .query(&[("t", "20")])
        .timeout(TIMEOUT)
        .send()
        .await
        .map_err(proxy_unreachable)?;
    match response.status() {
        status if status.is_success() => Ok(()),
        StatusCode::NOT_FOUND => Err(ApiFailure::not_found("the container does not exist")),
        status => {
            tracing::warn!(
                status = status.as_u16(),
                "the Docker proxy refused a restart"
            );
            Err(ApiFailure::upstream("the Docker proxy refused the request"))
        }
    }
}

fn proxy_unreachable(error: reqwest::Error) -> ApiFailure {
    tracing::warn!(%error, "the Docker proxy is unreachable");
    ApiFailure::upstream("the Docker proxy is unreachable")
}

/// Docker multiplexes stdout and stderr of a container without a terminal into frames of
/// an 8-byte header (stream, three zeros, big-endian length) and a payload. A container with
/// a terminal sends plain text, which is passed through.
fn demultiplex(raw: &[u8]) -> String {
    let framed = raw.len() >= 8 && raw[0] <= 2 && raw[1..4] == [0, 0, 0];
    if !framed {
        return String::from_utf8_lossy(raw).into_owned();
    }
    let mut out = Vec::with_capacity(raw.len());
    let mut rest = raw;
    while rest.len() >= 8 {
        let size = usize::try_from(u32::from_be_bytes([rest[4], rest[5], rest[6], rest[7]]))
            .unwrap_or(usize::MAX);
        let end = 8usize.saturating_add(size).min(rest.len());
        out.extend_from_slice(&rest[8..end]);
        rest = &rest[end..];
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests;

//! Every HTTP request as a logged process. The route's pattern is logged, never the path: a
//! path can hold a chat's reference, and a query can hold a question.

use axum::extract::{MatchedPath, Request};
use axum::http::HeaderValue;
use axum::middleware::Next;
use axum::response::Response;

use crate::logging::{Outcome, note, observe, trace_id};
use crate::process;

/// The health routes are asked every few seconds by Docker; they are steps, not processes.
const QUIET: [&str; 2] = ["/healthz", "/readyz"];

impl Outcome for Response {
    fn outcome(&self) -> &'static str {
        if self.status().is_server_error() {
            "failed"
        } else {
            "ok"
        }
    }
    fn reason(&self) -> Option<String> {
        self.status()
            .is_server_error()
            .then(|| format!("HTTP {}", self.status().as_u16()))
    }
}

/// Middleware for a whole router: takes the caller's trace or starts one, logs the request
/// when it is answered, and sends the trace back.
pub async fn log_requests(request: Request, next: Next) -> Response {
    let received = request
        .headers()
        .get(trace_id::HTTP_HEADER)
        .and_then(|value| value.to_str().ok());
    let trace = trace_id::accept(received);
    let route = request
        .extensions()
        .get::<MatchedPath>()
        .map_or("unmatched", MatchedPath::as_str)
        .to_string();
    let method = request.method().as_str().to_string();
    let header = HeaderValue::from_str(&trace).ok();
    let mut response = trace_id::scope(trace, async move {
        let span = if QUIET.contains(&route.as_str()) {
            process!(trace, "http.request", method, route)
        } else {
            process!("http.request", method, route)
        };
        observe(span, async {
            let response = next.run(request).await;
            note("status", response.status().as_u16());
            response
        })
        .await
    })
    .await;
    if let Some(header) = header {
        response.headers_mut().insert(trace_id::HTTP_HEADER, header);
    }
    response
}

#[cfg(test)]
mod tests;

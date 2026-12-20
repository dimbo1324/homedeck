//! One id for everything that follows from one cause. It is made where work begins (a
//! request, a scheduled job, a pass over the archive), travels in a header of every event
//! and request, and is on every log line written meanwhile, in whichever service.

use std::future::Future;

use crate::ids;

/// The header of an event on the bus.
pub const EVENT_HEADER: &str = "Homedeck-Trace";
/// The header of an HTTP request between services.
pub const HTTP_HEADER: &str = "x-homedeck-trace";

const MAX_LEN: usize = 64;

tokio::task_local! {
    static TRACE: String;
}

/// The trace the current task works for.
pub fn current() -> Option<String> {
    TRACE.try_with(Clone::clone).ok()
}

/// The current trace, or a new one where work begins.
pub fn current_or_new() -> String {
    current().unwrap_or_else(ids::new_event_id)
}

/// A trace id received from outside: anything that does not look like one is replaced, so a
/// header cannot smuggle text into the logs.
pub fn accept(received: Option<&str>) -> String {
    received
        .filter(|id| {
            (1..=MAX_LEN).contains(&id.len())
                && id
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        })
        .map_or_else(ids::new_event_id, str::to_string)
}

/// Runs `work` under `trace`. A task started inside does not inherit it: wrap that too.
pub async fn scope<F: Future>(trace: String, work: F) -> F::Output {
    TRACE.scope(trace, work).await
}

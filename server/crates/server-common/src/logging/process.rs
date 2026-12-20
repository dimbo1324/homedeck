//! A process: a piece of work with a name, a duration and an outcome. Each writes one line
//! when it ends, whatever way it ends. That line is the unit this system's logs are made of;
//! see `docs/logging.md`.

use std::cell::RefCell;
use std::fmt::Display;
use std::future::Future;

use tracing::{Instrument, Span};

use super::layer::{ERROR, NOTES_FIELD, OUTCOME};
use crate::bus::HandlerError;

/// How a piece of work ended, as its log line says it.
pub trait Outcome {
    fn outcome(&self) -> &'static str;
    /// Identifiers and reasons only: it goes into the log.
    fn reason(&self) -> Option<String>;
}

impl<T, E: Display> Outcome for Result<T, E> {
    fn outcome(&self) -> &'static str {
        if self.is_ok() { "ok" } else { "failed" }
    }
    fn reason(&self) -> Option<String> {
        self.as_ref().err().map(ToString::to_string)
    }
}

impl Outcome for Result<(), HandlerError> {
    fn outcome(&self) -> &'static str {
        match self {
            Ok(()) => "ok",
            Err(HandlerError::Retry(_)) => "retry",
            Err(HandlerError::Fatal(_)) => "failed",
        }
    }
    fn reason(&self) -> Option<String> {
        match self {
            Ok(()) => None,
            Err(HandlerError::Retry(reason) | HandlerError::Fatal(reason)) => Some(reason.clone()),
        }
    }
}

#[derive(Default)]
struct Notes {
    skipped: bool,
    fields: serde_json::Map<String, serde_json::Value>,
}

tokio::task_local! {
    static NOTES: RefCell<Notes>;
}

/// Adds a field to the line the current process ends with: what it counted, what it chose.
pub fn note(name: &'static str, value: impl Into<serde_json::Value>) {
    let _ = NOTES.try_with(|notes| {
        notes
            .borrow_mut()
            .fields
            .insert(name.to_string(), value.into())
    });
}

/// Says the current process had nothing to do: its outcome is `skipped`, not `ok`.
pub fn skipped() {
    let _ = NOTES.try_with(|notes| notes.borrow_mut().skipped = true);
}

/// Runs `work` as the process `span` describes (made with [`crate::process!`]) and records
/// how it ended. Dropped half-way, the process is logged as `unfinished`.
///
/// `work` goes to the heap: held inline, each wrapper here would carry the whole inner future,
/// so processes nested a few deep multiplied their callers' futures and overflowed the stack.
pub fn observe<F>(span: Span, work: F) -> impl Future<Output = F::Output>
where
    F: Future,
    F::Output: Outcome,
{
    let work = Box::pin(work);
    async move {
        let (result, notes) = NOTES
            .scope(RefCell::default(), async {
                let result = work.await;
                (result, NOTES.with(RefCell::take))
            })
            .instrument(span.clone())
            .await;
        settle(&span, &result, notes);
        result
    }
}

/// [`observe`] for work that does not wait.
pub fn observe_sync<R: Outcome>(span: &Span, work: impl FnOnce() -> R) -> R {
    let (result, notes) = span.in_scope(|| {
        NOTES.sync_scope(RefCell::default(), || {
            let result = work();
            (result, NOTES.with(RefCell::take))
        })
    });
    settle(span, &result, notes);
    result
}

fn settle<R: Outcome>(span: &Span, result: &R, notes: Notes) {
    let outcome = match result.outcome() {
        "ok" if notes.skipped => "skipped",
        outcome => outcome,
    };
    span.record(OUTCOME, outcome);
    if let Some(reason) = result.reason() {
        span.record(ERROR, reason.as_str());
    }
    if !notes.fields.is_empty() {
        span.record(
            NOTES_FIELD,
            serde_json::Value::Object(notes.fields).to_string().as_str(),
        );
    }
}

/// Names a process: `process!("indexer.chat_sync", chat_id)`. A level may come first
/// (`process!(debug, "bus.publish", subject)`): `info`, the default, is for work an owner
/// would ask about, `debug` for the steps inside it, `trace` for each item of a step. What is
/// known only later is added with [`note`].
#[macro_export]
macro_rules! process {
    (debug, $name:literal $(, $($fields:tt)*)?) => {
        $crate::__process!(tracing::Level::DEBUG, $name $(, $($fields)*)?)
    };
    (trace, $name:literal $(, $($fields:tt)*)?) => {
        $crate::__process!(tracing::Level::TRACE, $name $(, $($fields)*)?)
    };
    ($name:literal $(, $($fields:tt)*)?) => {
        $crate::__process!(tracing::Level::INFO, $name $(, $($fields)*)?)
    };
}

#[doc(hidden)]
#[macro_export]
macro_rules! __process {
    ($level:expr, $name:literal $(, $($fields:tt)*)?) => {
        tracing::span!(
            $level,
            $name,
            outcome = tracing::field::Empty,
            error = tracing::field::Empty,
            notes = tracing::field::Empty,
            $($($fields)*)?
        )
    };
}

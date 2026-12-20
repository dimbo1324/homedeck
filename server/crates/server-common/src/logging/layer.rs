//! Writes every event and every finished process as one flat JSON object
//! (`contracts/logging/log-line.schema.json`): the fields of the enclosing processes are on
//! the line itself, so a search by `chat_id` or `trace` needs no joining of lines.

use std::fmt;
use std::io::Write;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use serde_json::{Map, Value};
use tracing::field::{Field, Visit};
use tracing::span::{Attributes, Id, Record};
use tracing::{Event, Level, Metadata, Subscriber};
use tracing_subscriber::Layer;
use tracing_subscriber::layer::Context;
use tracing_subscriber::registry::LookupSpan;

use super::guard::guard;
use super::trace_id;

/// The field every process declares; a span without it only lends its fields to the lines
/// written inside.
pub(super) const OUTCOME: &str = "outcome";
pub(super) const ERROR: &str = "error";
/// What [`super::process::note`] gathered, as one JSON object; its members become fields.
pub(super) const NOTES_FIELD: &str = "notes";
const UNFINISHED: &str = "unfinished";

/// Where lines go. Standard output in a service; a buffer in a test.
pub trait Sink: Send + Sync + 'static {
    fn line(&self, line: &[u8]);
}

pub struct Stdout;

impl Sink for Stdout {
    fn line(&self, line: &[u8]) {
        // Nothing can be reported about a closed standard output.
        let _ = std::io::stdout().lock().write_all(line);
    }
}

#[derive(Default)]
struct Fields(Map<String, Value>);

impl Fields {
    fn put(&mut self, field: &Field, value: Value) {
        let name = field.name().trim_start_matches("r#");
        let name = if name == "message" { "msg" } else { name };
        self.0.insert(name.to_string(), guard(name, value));
    }
}

impl Visit for Fields {
    fn record_f64(&mut self, field: &Field, value: f64) {
        self.put(field, Value::from(value));
    }
    fn record_i64(&mut self, field: &Field, value: i64) {
        self.put(field, Value::from(value));
    }
    fn record_u64(&mut self, field: &Field, value: u64) {
        self.put(field, Value::from(value));
    }
    fn record_bool(&mut self, field: &Field, value: bool) {
        self.put(field, Value::from(value));
    }
    fn record_str(&mut self, field: &Field, value: &str) {
        if field.name() == NOTES_FIELD
            && let Ok(Value::Object(notes)) = serde_json::from_str(value)
        {
            for (name, value) in notes {
                let value = guard(&name, value);
                self.0.insert(name, value);
            }
            return;
        }
        self.put(field, Value::from(value));
    }
    fn record_error(&mut self, field: &Field, value: &(dyn std::error::Error + 'static)) {
        self.put(field, Value::from(value.to_string()));
    }
    fn record_debug(&mut self, field: &Field, value: &dyn fmt::Debug) {
        self.put(field, Value::from(format!("{value:?}")));
    }
}

struct SpanData {
    started: Instant,
    is_process: bool,
    trace: Option<String>,
    fields: Map<String, Value>,
}

pub struct JsonLayer {
    service: String,
    sink: Arc<dyn Sink>,
    starts: Arc<AtomicBool>,
}

impl JsonLayer {
    pub fn new(service: &str, sink: Arc<dyn Sink>, starts: Arc<AtomicBool>) -> Self {
        Self {
            service: service.to_string(),
            sink,
            starts,
        }
    }

    fn write<S>(
        &self,
        metadata: &Metadata<'_>,
        scope: Option<tracing_subscriber::registry::Scope<'_, S>>,
        own: Map<String, Value>,
    ) where
        S: Subscriber + for<'a> LookupSpan<'a>,
    {
        let mut line = Map::new();
        line.insert(
            "ts".into(),
            Value::from(format!("{:.6}", jiff::Timestamp::now())),
        );
        line.insert("level".into(), Value::from(level(metadata.level())));
        line.insert("service".into(), Value::from(self.service.as_str()));
        line.insert("target".into(), Value::from(metadata.target()));
        line.insert("msg".into(), Value::from(""));

        let mut processes: Vec<&'static str> = Vec::new();
        let mut inherited = Map::new();
        let mut trace = None;
        for span in scope
            .into_iter()
            .flat_map(tracing_subscriber::registry::Scope::from_root)
        {
            let extensions = span.extensions();
            let Some(data) = extensions.get::<SpanData>() else {
                continue;
            };
            if data.is_process {
                processes.push(span.name());
            }
            if data.trace.is_some() {
                trace.clone_from(&data.trace);
            }
            for (name, value) in &data.fields {
                if name != OUTCOME && name != ERROR {
                    inherited.insert(name.clone(), value.clone());
                }
            }
        }
        if let Some(trace) = trace.or_else(trace_id::current) {
            line.insert("trace".into(), Value::from(trace));
        }
        if let Some(process) = processes.pop() {
            line.insert("process".into(), Value::from(process));
            if !processes.is_empty() {
                line.insert("within".into(), Value::from(processes.join(" > ")));
            }
        }
        line.append(&mut inherited);
        let mut own = own;
        line.append(&mut own);
        if let Ok(mut bytes) = serde_json::to_vec(&Value::Object(line)) {
            bytes.push(b'\n');
            self.sink.line(&bytes);
        }
    }
}

fn level(level: &Level) -> &'static str {
    match *level {
        Level::ERROR => "error",
        Level::WARN => "warn",
        Level::INFO => "info",
        Level::DEBUG => "debug",
        Level::TRACE => "trace",
    }
}

impl<S> Layer<S> for JsonLayer
where
    S: Subscriber + for<'a> LookupSpan<'a>,
{
    fn on_new_span(&self, attributes: &Attributes<'_>, id: &Id, ctx: Context<'_, S>) {
        let Some(span) = ctx.span(id) else { return };
        let mut fields = Fields::default();
        attributes.record(&mut fields);
        let is_process = attributes.metadata().fields().field(OUTCOME).is_some();
        span.extensions_mut().insert(SpanData {
            started: Instant::now(),
            is_process,
            trace: trace_id::current(),
            fields: fields.0,
        });
        if is_process && self.starts.load(Ordering::Relaxed) {
            let own = Map::from_iter([("msg".to_string(), Value::from("started"))]);
            self.write(attributes.metadata(), ctx.span_scope(id), own);
        }
    }

    fn on_record(&self, id: &Id, values: &Record<'_>, ctx: Context<'_, S>) {
        let Some(span) = ctx.span(id) else { return };
        let mut fields = Fields::default();
        values.record(&mut fields);
        if let Some(data) = span.extensions_mut().get_mut::<SpanData>() {
            data.fields.append(&mut fields.0);
        }
    }

    fn on_event(&self, event: &Event<'_>, ctx: Context<'_, S>) {
        let mut fields = Fields::default();
        event.record(&mut fields);
        self.write(event.metadata(), ctx.event_scope(event), fields.0);
    }

    fn on_close(&self, id: Id, ctx: Context<'_, S>) {
        let Some(span) = ctx.span(&id) else { return };
        let own = {
            let extensions = span.extensions();
            let Some(data) = extensions.get::<SpanData>().filter(|data| data.is_process) else {
                return;
            };
            let elapsed = u64::try_from(data.started.elapsed().as_millis()).unwrap_or(u64::MAX);
            let mut own = Map::from_iter([
                ("msg".to_string(), Value::from("finished")),
                (
                    OUTCOME.to_string(),
                    data.fields
                        .get(OUTCOME)
                        .cloned()
                        .unwrap_or_else(|| UNFINISHED.into()),
                ),
                ("elapsed_ms".to_string(), Value::from(elapsed)),
            ]);
            if let Some(error) = data.fields.get(ERROR) {
                own.insert(ERROR.to_string(), error.clone());
            }
            own
        };
        self.write(span.metadata(), ctx.span_scope(&id), own);
    }
}

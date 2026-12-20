//! Shared by the command tests: a context talking to mock servers.

use crate::client::Client;
use crate::commands::Context;

pub(crate) const TOKEN: &str = "test-token";

pub(crate) fn client(api: &str, agent: &str) -> Client {
    Client::new(api.to_string(), agent.to_string(), TOKEN.to_string()).expect("a client")
}

pub(crate) fn context(api: &str, agent: &str, json: bool) -> Context {
    Context::new(client(api, agent), json)
}

pub(crate) fn output(context: &Context) -> String {
    context.captured.lock().expect("a lock").clone()
}

pub(crate) fn chat_json(reference: &str, chat_id: Option<i64>) -> serde_json::Value {
    serde_json::json!({
        "reference": reference, "name": "Bancos", "chat_id": chat_id, "title": "Bancos del Uruguay",
        "username": null, "kind": "supergroup", "enabled": true, "local_only": false, "tags": ["banks"],
        "lang_hint": "es", "messages": 120, "first_at": null, "last_at": "2026-12-20T10:00:00Z",
        "phase": "live", "paused": false, "lag_s": 5, "resolution": "found"
    })
}

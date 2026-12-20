# Contracts

The shapes services agree on. Rust: `crates/server-common/src/{events,subjects,ctl,api}.rs`.
Python: `python/common/homedeck_common/{events,subjects,clients}.py`. Field names are
identical on both sides; a change lands in both in one commit, and an incompatible event
change takes a new envelope version `v`.

- [`events/`](events/) — the envelope and every subject's payload, as JSON Schema
  (draft 2020-12).
- [`http/control-api.md`](http/control-api.md) — the control API.
- [`http/agent.md`](http/agent.md) — the agent's HTTP API and MCP endpoint.

The OpenAPI document for the control API (`openapi/control-api.yaml`, spec §9.1) will be
generated once the service builds; until then `http/` is the reference.

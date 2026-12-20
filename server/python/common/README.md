# homedeck-common

The shared layer of the Python services. It mirrors the Rust `server-common` crate.

| Module | Mirrors | What it holds |
|---|---|---|
| `settings` | `env.rs`, `config.rs` | `ServiceEnv` (same variables and defaults), `DataPaths`, `ServerConfig` (`server.toml`) |
| `secrets` | `secret.rs` | `read_secret`, `read_optional_secret`, `SecretStr` (never printed) |
| `logging` | `telemetry.rs` | structlog JSON; drops `text`, `phone`, `code`, `password`, `token` ...; scrubs bot tokens |
| `events`, `subjects` | `events.rs`, `subjects.rs` | envelope and every payload; streams, subjects, consumers, backoff |
| `bus` | `bus.rs` | `Bus` (publish with `Nats-Msg-Id`, request, alert) and `run_consumer` with the delivery rules |
| `db` | `server-db` | asyncpg pool, `FailedJobs`, `PgHeartbeat`, `event_dedup` helpers |
| `heartbeat`, `health`, `gpu_lock`, `shutdown` | same names | 30 s heartbeat, `/healthz` and `/readyz`, the GPU KV lock, graceful stop |
| `api`, `ctl`, `clients` | `api.rs`, `ctl.rs` | the HTTP DTOs, the collector protocol, `ControlApiClient` and `AgentClient` |
| `urls` | `knowledge-core/urls.rs` | extract, normalise, hash, `t.me` message links |
| `cache_keys` | `cache_keys.rs` | Valkey key names |

A handler returns normally to acknowledge, raises `HandlerRetry` for what may succeed later and
`HandlerFatal` for what never will.

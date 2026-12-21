# control-api

The single management API of HomeDeck Server (spec 4.2.2, 4.3, 6.12-6.14). The bot, `hdctl`
and MCP are thin clients of it. Rust, axum 0.8.

## What it owns

- **Migrations.** The only service that runs `server_db::migrate` (the others wait for its
  `/readyz`) and the only one that provisions the JetStream streams and the `locks` bucket.
- **The HTTP API** under `/v1`, bodies from `server_common::api`. Every call carries
  `Authorization: Bearer <internal_token>`, `X-Actor` and optionally `X-Channel`. Every
  mutating call is written to `audit_log` (route pattern and a redacted copy of the body;
  never a path parameter, since a chat key may be an invitation link).
- **The scheduler** (F-SCH-1): a six-field cron parser over `jiff`, state and misfire policy
  in `schedules`, a tick every 30 s.
- **The wake-up procedure** (F-SCH-3/4): at start and whenever the process notices a gap longer
  than two minutes between its own ticks (sleep, hibernation), it applies each schedule's
  misfire policy, records a `wake_events` row and raises the `wake` alert.
- **Heartbeat relay and service monitor**: records `evt.heartbeat.*` (the linker has no
  database), alerts once when a service is silent for 180 s and once when it returns.
- **The digest workflow**: approve, publish, reject, rewrite, remove an item, edit the text,
  feedback, the auto-publish loop.

## Conventions of the API

- Errors are `ApiError` bodies with the codes of `server_common::api::ApiError`.
- A dangerous action (delete a chat, trim, logout, restart, enabling auto digests) answers
  `409 confirmation_required` unless the body (or the query string) carries `confirm: true`.
- The 2FA password is accepted only with `X-Channel: cli`.
- Collector commands that return data answer with the collector's reply as is
  (`{"outcome": "trimmed", ...}`, `{"outcome": "checked", ...}`); commands that only act answer
  `Accepted`. `GET /v1/telegram/dialogs` answers an array of `DialogWire`.
- `GET /v1/chats/{key}`-style keys are a chat id, a `chats.toml` reference or a library name;
  URL-encode them.

## Configuration

| Variable | Default |
|---|---|
| `HOMEDECK_HTTP_ADDR` | `0.0.0.0:8080` |
| `DOCKER_PROXY_URL` | `http://docker-proxy:2375`; set to nothing, the log archive is skipped |
| `COMPOSE_PROJECT_NAME` | `homedeck-server` (containers are `<project>-<service>-1`) |
| `LITELLM_DATABASE` | `litellm` (same credentials as the main database) |
| `VALKEY_URL` | `redis://valkey:6379` |

Plus the shared environment of `server_common::env::ServiceEnv`.

## Runtime needs

`pg_dump` and `pg_restore` (the `postgresql-client` package) must be in the image: the nightly backup and the restore check run them. Backups: `docs/backups.md`.
The API never mounts the Docker socket; logs and restarts go through docker-socket-proxy and
only for the allowlisted compose services.

## Deviations

- No `utoipa` annotations yet; the HTTP contract documents are written separately.
- Restarting `control-api` itself is not on the allowlist.

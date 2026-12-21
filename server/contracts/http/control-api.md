# Control API — HTTP contract

Base: `http://control-api:8080` inside Docker, `http://<tailscale-ip>:8080` from the working
laptop. Bodies are JSON; their types are in `crates/server-common/src/api.rs` (names below).

**Every request** carries:

| Header | Value |
|---|---|
| `Authorization` | `Bearer <internal_token>` |
| `X-Actor` | `tg:<telegram id>`, `cli`, `mcp`, `system` — recorded in `audit_log` |
| `X-Channel` | `bot`, `cli`, `mcp`, `scheduler` |

**Errors** are `ApiError {code, message}` with codes `unauthorized` (401), `forbidden` (403),
`not_found` (404), `bad_request` (400), `conflict` (409), `confirmation_required` (409),
`collector_unavailable` (503), `upstream` (502), `internal` (500).

**Dangerous actions** need `"confirm": true` in the body, which the bot sends only after a
confirmation button pressed within 60 s: deleting a chat, trimming, logging out, restarting a
service, switching digests to auto mode.

`{key}` of a chat is a chat id, a `chats.toml` reference or a library name.

## Health

| Method | Path | Response |
|---|---|---|
| GET | `/healthz` | `ok` |
| GET | `/readyz` | readiness of Postgres and NATS |

## Status and chats

| Method | Path | Body | Response |
|---|---|---|---|
| GET | `/v1/status` | — | `StatusReport` |
| GET | `/v1/chats` | — | `[ChatView]` |
| POST | `/v1/chats` | `AddChat` | `ChatView` |
| PATCH | `/v1/chats/{key}` | `UpdateChat` | `ChatView` |
| DELETE | `/v1/chats/{key}` | `Confirm` | `Accepted` |
| POST | `/v1/chats/{key}/pause` | — | `Accepted` |
| POST | `/v1/chats/{key}/resume` | — | `Accepted` |
| POST | `/v1/chats/{key}/recheck` | `RecheckRequest` | `Accepted` |
| POST | `/v1/chats/{key}/refetch` | — | `Accepted` |
| POST | `/v1/chats/{key}/backfill-deeper` | — | `Accepted` |
| POST | `/v1/collector/pause` | — | `Accepted` |
| POST | `/v1/collector/resume` | — | `Accepted` |
| POST | `/v1/collector/trim` | `TrimRequest` | collector's `Trimmed` reply |
| POST | `/v1/collector/check` | `CheckRequest` | collector's `Checked` reply |

## Telegram account

| Method | Path | Body | Response |
|---|---|---|---|
| POST | `/v1/telegram/login/start` | `LoginStart` | `LoginState` |
| POST | `/v1/telegram/login/code` | `LoginCode` (separators allowed and removed) | `LoginState` |
| POST | `/v1/telegram/login/password` | `LoginPassword` — **only with `X-Channel: cli`** | `LoginState` |
| POST | `/v1/telegram/logout` | `Confirm` | `Accepted` |
| GET | `/v1/telegram/dialogs` | — | `[DialogWire]` |

## Digests

| Method | Path | Body | Response |
|---|---|---|---|
| GET | `/v1/digests?status=` | — | `[DigestView]` |
| GET | `/v1/digests/{id}` | — | `DigestView` |
| GET | `/v1/digests/{id}/rendering` | — | `DigestRendering` |
| POST | `/v1/digests` | `BuildDigest` | `Accepted` (job id) |
| POST | `/v1/digests/{id}/approve` | — | `DigestView` |
| POST | `/v1/digests/{id}/publish` | — | `DigestView` |
| POST | `/v1/digests/{id}/reject` | — | `DigestView` |
| POST | `/v1/digests/{id}/rewrite` | `RewriteDigest` | `Accepted` |
| POST | `/v1/digests/{id}/items/{n}/remove` | — | `DigestView` |
| PUT | `/v1/digests/{id}/content` | `EditDigest` | `DigestView` |
| POST | `/v1/digests/{id}/feedback` | `DigestFeedback` | `Accepted` |
| POST | `/v1/digests/{id}/published` | `DigestPublished` (from the bot) | `DigestView` |
| GET | `/v1/digests/mode` | — | `DigestModeView` |
| PUT | `/v1/digests/mode` | `DigestModeView` + `confirm` for `auto` | `DigestModeView` |

## Jobs, maintenance, insight

| Method | Path | Body | Response |
|---|---|---|---|
| GET | `/v1/jobs` | — | `[JobView]` |
| POST | `/v1/jobs/{name}/run` | — | `Accepted` |
| POST | `/v1/reindex` | `ReindexRequest` | `Accepted` |
| POST | `/v1/backup` | — | `BackupResult` (the database backup in volumes, then the log archive) |
| GET | `/v1/backups` | — | `BackupList` |
| POST | `/v1/backup/check` | `BackupCheckRequest` (`id` optional: the newest) | `BackupCheckResult` |
| GET | `/v1/media/queues` | — | `MediaQueues` |
| GET | `/v1/usage?period=day\|week` | — | `UsageReport` |
| GET | `/v1/interests` | — | `InterestsView` |
| POST | `/v1/interests/examples` | `AddInterestExample` | `Accepted` |
| GET | `/v1/logs/{service}?n=` | — | `LogLines` |
| POST | `/v1/services/{service}/restart` | `Confirm` | `Accepted` |
| GET | `/v1/settings` | — | `SettingsView` |
| PATCH | `/v1/settings` | `SettingsPatch` | `SettingsView` |
| GET | `/v1/cleanup` | — | `CleanupOverview` (size and items per target) |
| POST | `/v1/cleanup/prepare` | `CleanupPrepareRequest` | `CleanupPlan` (single-use token, 10 minutes, bound to the actor and the targets) |
| POST | `/v1/cleanup/run` | `CleanupRunRequest` (`token`, `phrase`) | `CleanupResult`; only the bot and `hdctl` may call prepare and run; the phrase is required when every target is chosen |
| GET | `/v1/storage` | — | `StorageOverview`: every part of the registry with `attached`, `online`, what it is active for, and what it held when last counted (chats, messages, bytes, dates, `offline_since`) |
| POST | `/v1/storage/switch/prepare` | `StorageSwitchPrepareRequest` (`number`, `only`) | `StorageSwitchPlan` (single-use token, 10 minutes, bound to the actor and the part); only the bot and `hdctl` may call prepare and run |
| POST | `/v1/storage/switch/run` | `StorageSwitchRunRequest` (`token`) | `StorageSwitchResult`: one step per kind (`archive`, `backups`, `exports`), each `ok` or `failed` with a fixed `reason` |
| POST | `/v1/audit` | `AuditRecord` | `Accepted` |

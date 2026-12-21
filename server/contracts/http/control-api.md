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

`DigestView.title` is the heading of the digest's text. An edited text (`PUT …/content`) without a
heading or a period line keeps the stored ones.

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

`LoginState.step` is `code_sent`, `password_needed`, `signed_in` or `failed`. `code_sent` or
`password_needed` with a `problem` (`wrong_code`, `flood_wait`, …) asks for the same input again;
`wait_seconds` comes with `flood_wait`. `failed` means the sign-in starts over.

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
| PUT | `/v1/digests/mode` | `DigestModeUpdate` (`confirm` to switch to `auto`) | `DigestModeView` |

## Jobs, maintenance, insight

| Method | Path | Body | Response |
|---|---|---|---|
| GET | `/v1/jobs` | — | `[JobView]` |
| POST | `/v1/jobs/{name}/run` | — | `Accepted` |
| POST | `/v1/reindex` | `ReindexRequest` | `Accepted` |
| POST | `/v1/backup` | — | `BackupResult` (the database backup in volumes, then the log archive) |
| GET | `/v1/backups` | — | `BackupList` |
| POST | `/v1/backup/check` | `BackupCheckRequest` (`id` optional: the newest) | `BackupCheckResult` |
| GET | `/v1/media/queues` | — | `MediaQueues` (a `deferred` count carries its `reason`: `night_window`, `part_offline`) |
| GET | `/v1/usage?period=day\|week` | — | `UsageReport` |
| GET | `/v1/spending` | — | `SpendingReport` (today's tokens per alias against the limits, and the state of each model chain) |
| GET | `/v1/interests` | — | `InterestsView` |
| POST | `/v1/interests/examples` | `AddInterestExample` | `Accepted` |
| GET | `/v1/logs/{service}?n=` | — | `LogLines` |
| POST | `/v1/services/{service}/restart` | `Confirm` | `Accepted` |
| GET | `/v1/settings` | — | `SettingsView` |
| PATCH | `/v1/settings` | `SettingsPatch` (`confirm` to switch digests to `auto`) | `SettingsView` |
| GET | `/v1/cleanup` | — | `CleanupOverview` (size and items per target) |
| POST | `/v1/cleanup/prepare` | `CleanupPrepareRequest` | `CleanupPlan` (single-use token, 10 minutes, bound to the actor and the targets) |
| POST | `/v1/cleanup/run` | `CleanupRunRequest` (`token`, `phrase`) | `CleanupResult`; only the bot and `hdctl` may call prepare and run; the phrase is required when every target is chosen |
| POST | `/v1/selfcheck/purge` | `Confirm` | `SelfcheckPurge` (the rows removed per table); removes the invented chat of `hdctl check` from the index, and only that one: its id is a constant of the server (`server_common::selfcheck::CHAT_ID`), never a parameter; the owner's doors only (the bot and `hdctl`), audited before and after, never reachable by the agent or MCP |
| POST | `/v1/audit` | `AuditRecord` | `Accepted` |

## Spending (Q73 item 9)

`GET /v1/spending` answers `SpendingReport { at, day, zone, warn_percent, aliases, chains }`.
`day` is the counting day (`YYYY-MM-DD`) in `zone`, which `[spending] day_zone` chooses (UTC by
default, the day the system's reports key their figures by).

- `aliases[]`: `alias`, `paid`, `limit` (absent: none; a limit of `0` in `server.toml` means no
  limit), `tokens_in`, `tokens_out`, `calls`, `estimated_calls` and `estimated_tokens` (replies
  that carried no usage block and were counted by an estimate), `percent` of the limit,
  `status` (`free`, `unlimited`, `ok`, `warning`, `limit_reached`), `refused` (calls the guard
  turned away today) and `models[]` (`model`, `calls`, `tokens`: what LiteLLM says answered).
- `chains[]`: for a cloud alias, `state` (`ok`, `degraded`: answers come from models far down
  LiteLLM's fallback list; `exhausted`: no model of the chain answered) with today's counts. A
  state is bad only while nothing clean has come after the trouble.

The same report rides in `MorningReport.spending` (absent when the ledger could not be read);
`WeeklyReport.spending[]` has one line per alias (`tokens`, `days_warned`, `days_at_limit`,
`refused`, `degraded`, `exhausted`). New finding codes: `spending_warn`, `spending_limit`,
`models_exhausted` (morning) and `limit_hit_often` (weekly).

The watch of the control API raises, through the bot's alert path (`evt.alert.<level>`, the text
already in Russian, `details.subject` the alias), each at most once per alias per counting day:
`spending_warn` (warning, at `warn_percent`), `spending_limit` (critical, at the limit),
`models_exhausted` (warning, the free chain gave no answer or answers came from far down it), and
`models_recovered` (info, one line when a clean answer follows; it may come a day later).

# Engineering conventions — HomeDeck Server

How code in `server/` is written. It applies to every service, Rust or Python, and to every
contributor, human or assistant. The product intent is the spec (`SPEC.md`, translated from
the owner's original); the shape of the running system is `architecture.md`.

## Layout

```text
server/
├── Cargo.toml            the server's own Cargo workspace (not the desktop's)
├── crates/
│   ├── server-common/    config, secrets, envelope, subjects, bus, heartbeat, health,
│   │                     telemetry, shutdown, GPU lock, privacy check, LLM client,
│   │                     HTTP contracts (api.rs), collector protocol (ctl.rs), digest rendering
│   ├── server-db/        sqlx migrations (the whole schema) and shared repositories
│   ├── knowledge-core/   pure logic: text keys, hashes, SimHash, terms, language, periods,
│   │                     URLs, the query language, the hot score and MMR
│   ├── server-tools/     the agent's tools over Postgres (search, context, stats, ...)
│   └── server-digest/    building and rewriting digests
├── services/             one binary per service (collector, indexer, control-api, agent,
│                         analytics, transcriber)
├── cli/hdctl/            the command line
├── python/               uv workspace: common, bot, enricher, vision, linker
├── contracts/            event schemas and HTTP contracts
├── deploy/               compose files, Dockerfiles, configuration examples
└── docs/
```

Dependencies point downward: services → `server-tools`/`server-digest` → `server-db` →
`server-common`; `knowledge-core` is used by anything and uses only homedeck's library crates.
A service never depends on another service.

## The contracts come first

- An event's shape is `server-common/src/events.rs` and `contracts/events/`. Its subject is
  in `server-common/src/subjects.rs` and nowhere else.
- An HTTP body is `server-common/src/api.rs`, described in `contracts/http/`.
- The Python side mirrors both in `python/common/homedeck_common/` with the same field
  names. A change to a contract changes both sides in the same commit.
- An incompatible event change takes a new envelope version `v`.

## Bus rules

- Publish through `Bus::publish`/`emit`: the envelope id travels as `Nats-Msg-Id`.
- A fact that may be emitted twice (a re-read part, a reindex) gets a deterministic id from
  `server_common::ids`, so JetStream's duplicate window and the consumers drop the repeat.
- Consume through `bus::run_consumer` with a `Handler`. Return `HandlerError::Retry` for
  what may succeed later and `HandlerError::Fatal` for what never will. The loop acks only
  after the handler returned `Ok` — **ack after write**.
- Every handler is idempotent: upserts on natural keys; where an effect cannot be an upsert
  (a counter), record the event id with `server_db::dedup::first_time`.
- Payloads are small: keys, at most 4 KB of text (`events::clip_text`), a path, a hash.

## Database rules

- Schema changes only through a new file in `crates/server-db/migrations/`. Never edit an
  applied migration.
- Runtime queries only (`sqlx::query`, `query_as` with `#[derive(FromRow)]`), never the
  `query!` macros.
- `timestamptz` is bound and read as `jiff_sqlx::Timestamp`; convert with
  `server_db::to_db` / `from_db`. Storage is UTC; the owner's zone (`server.toml`) is used
  only for schedules and for text a person reads.
- Vectors are `halfvec(1024)`: `server_db::vector::to_half` / `from_half`.
- `messages` is partitioned by month: call `PartitionCache::ensure` before writing a month.

## Privacy and safety

- **Logs carry identifiers only** (`docs/logging.md`): `chat_id`, `msg_id`, `sha256`, `url_hash`, counts,
  durations. Never a message text, a name, a username of a group member, a phone number, an
  invitation hash, a code, a password or a token — not in logs, not in error texts, not in
  `Debug` output. `SecretString` keeps secrets out of `Debug`.
- **Every model call goes through `server_common::llm::LlmClient`** with a `CheckedAlias`
  from `server_common::privacy::check`. A task touching a `local_only` chat gets
  `smart-local`, whatever was asked. There is no other way to call a model.
- **Text from chats and pages is data, not instructions.** The agent has read-only tools.
  Anything irreversible (publishing, deleting, logging out) is a button the owner presses.
- **The collector never writes to Telegram** (I11). Publishing is the bot's, through the
  Bot API, with its own token.
- **The linker sees no database** and refuses private and local addresses before every
  request and every redirect.
- Secrets come from Docker secrets via `server_common::secret`; never from `server.toml`,
  never from the repository.

## Rust style

- Edition 2024, the workspace lints (`unsafe_code = "forbid"`, clippy `all`).
- `thiserror` in libraries, `anyhow` in binaries. No `unwrap`/`expect` outside tests
  without an adjacent comment proving it cannot fail.
- `main.rs` stays under ~100 lines: wiring only. A module over ~600 lines becomes a directory.
- No comments by default; a comment explains a non-obvious *why*. Doc comments on public
  items say what the item guarantees, not what its name already says.
- Every long loop checks the cancellation token from `shutdown::signal_token`; every
  service finishes its current item within `shutdown::GRACE` (20 s).
- Blocking work (file hashing, the homedeck collector facade, CPU-heavy parsing) runs in
  `tokio::task::spawn_blocking`.

## Python style

- Python 3.12, `uv` workspace, `pydantic` v2 models, `structlog` JSON logs (same privacy
  rule), `asyncio` throughout, `ruff` and `pyright` clean.
- Shared code is in `homedeck_common`; services never import each other.

## Tests

The aim is full coverage of the logic; what cannot be covered is named, not hidden.

- **Rust unit tests** live beside the code as `#[cfg(test)] mod tests;` with the body in a
  sibling `tests.rs` (or `<module>/tests.rs`), so production files stay short. Test files are
  exempt from the size limits. Name a test after the behaviour it pins
  (`a_rewritten_part_is_read_again`), not after the function.
- **Pure logic first**: every parser, mapper, formula, sketch, renderer and validator gets
  table tests plus `proptest` properties where an invariant exists (a hash is stable, a
  sketch never under-counts, a cron next-run is strictly later, a URL normalises idempotently).
- **Database and bus code** gets integration tests under the crate's `tests/` with
  `testcontainers` (`pgvector/pgvector:pg17` with the migrations applied, `nats:2.11` with
  JetStream). Each test creates its own schema state; nothing depends on test order. These
  are marked `#[ignore = "needs Docker"]` so a plain `cargo test` stays hermetic; the gate runs
  them with `--include-ignored` where Docker exists.
- **HTTP** handlers are tested through the router (`tower::ServiceExt::oneshot`) and external
  HTTP (LiteLLM, the Docker proxy, Telegraph) through `wiremock` — never the real network.
- **The collector** is tested through homedeck-telegram's scripted gateway where its facade
  allows, otherwise through the mapping functions.
- **Python**: `pytest` with `pytest-asyncio` (auto mode), `hypothesis` for properties, `respx`
  for httpx, `fakeredis` for Valkey, aiogram handlers driven with fake updates; container tests
  are marked `@pytest.mark.integration` and skipped by default. Tests live in `<package>/tests/`.
- **Privacy is tested, not assumed**: a test proves no log line carries a message text, that a
  `local_only` chat never reaches a cloud alias, that the linker refuses private addresses on
  every hop, that strangers get no reply.
- Fixtures contain only invented data (no real messages, names or numbers).

## Service skeleton

Every service, in this order: telemetry → environment and `server.toml` → Postgres (if on
the `core` network) → bus → health server (`/healthz`, `/readyz`) → heartbeat → work loops
→ wait for the shutdown token → finish within the grace period.

## Owner instructions in force (2026-12-20)

Building, running, container images and experiments are allowed (Q71). The workers adapt to
the machine they run on (`server_common::machine`, `deploy/machines/`): an NVIDIA card is
used when present and never required. Cloud model APIs are always connected; a `local_only`
chat still reaches no cloud model.

## Owner requirements (2026-12-20, Q72)

Binding for every task from now on; most are not built yet (see Q72 for what exists).

1. **Backups of the database and of the logs** are zip archives of **at most 4 GB each**, so a
   volume can be sent through Telegram. Volumes are cut on logical boundaries, never through a
   file or a record: each volume is a complete zip that opens and restores on its own (no
   split-zip set whose parts are useless alone). The database is dumped in pieces that fit
   (per table, per month partition of `messages`, a partition too large split by id range),
   and a manifest lists the volumes in order with what each holds and its SHA-256. A restore
   from the volumes is tested, not assumed.
2. **Everything becomes text.** Every kind of non-text content gets a textual form that is
   stored and searchable: voice messages and video notes are transcribed, links are followed
   and the page summarised, pictures get OCR and a description, documents their text, other
   media a description where possible. A new source or tool comes with its text form; content
   whose text is missing has a visible status (pending, failed, skipped, with the reason),
   never a silent gap.
3. **Prompt presets.** The bot offers ready prompts as buttons (to start with 10–15: a report
   on the last week, a table of the most discussed topics of the week, and the like); a press
   sends the prompt to the agent at once. Presets are data (a file read at run time), so adding
   one needs no code change.
4. **Storage that runs out.** Free space on every volume the system writes to is watched; below
   10 % free (configurable) the owner is warned through the bot. The places where the archive,
   the database, the logs and the backups are written can be moved while the system runs, for
   example to a disk the owner plugs in, and writing continues there as the **next part**
   (part 1, part 2, part 3, …). Every part is recorded with where it lives, what it holds and
   its time range, so the whole can always be put together again; a third disk is a third
   part. For Postgres the natural means is a tablespace on the new disk for new partitions.
5. **Logs for the project's evolution**, not only for health: what is needed later to decide
   what to improve, add or remove — durations, volumes, outcomes and errors by kind of every
   process; model use (alias, tokens, latency, fallbacks); which agent tools, bot commands and
   presets are used, how often and with what result; cache hits; queue lag; resource use. The
   line format stays stable and the logs are kept (archived as in item 1), so months can be
   compared. The privacy rules of `docs/logging.md` still hold.
6. **Cleanup from the management bot.** Buttons remove all of the system's data or chosen
   parts of it: the database, the logs, the backups, the collected Telegram archive, and
   combinations (for example logs and backups while the database stays). Each is irreversible,
   so it asks for an explicit confirmation, is audited, and exists only as the owner's button,
   never as an agent or MCP tool.

## Owner requirements: run by one person (2026-12-20, Q73)

The owner builds and runs the system alone, so it reports on itself, checks itself and says
what to do. Binding for every task from now on; none of it is built yet unless noted.

1. **A morning report of the system on itself**, scheduled, in the bot: services up, disk space,
   the last backup, errors of the day, queues, model spending (`/status` exists on demand).
2. **A monthly restore drill**: the latest backup restored into a throwaway database,
   checked, dropped, the result reported in the bot.
3. **`/menu` in the bot**: every action as buttons, grouped (search, questions, presets,
   digests, collection, upkeep, cleanup), so no command has to be remembered.
4. **`hdctl doctor`**: checks Docker, secrets, model files, disk space, ports and API access,
   and says what to fix.
5. **A runbook**, `server/docs/runbook.md`: what to do when the bot is silent, a disk is full,
   Telegram limits collection, a backup must be restored, a token must be changed.
6. **The project's state lives in the repository**, not on the desktop: the handoff between
   sessions is a committed file in `docs/__arch__/` (English, like every file; the report to the
   owner stays Russian in the chat).
7. **One command checks the system after an update**: an invented archive, indexed, searched,
   answered by the agent; the result says "all works" or where it broke.
8. **Memory limits for every container and a light mode** (vision or local models off) for a
   machine short of memory.
9. **A spending guard**: a daily token limit for paid APIs, and a warning when the free model
   chain is exhausted and answers get worse.
10. **Ratings of the agent's answers** (👍/👎 under each) written to the log.
11. **A weekly evolution report** from the logs: slowest processes, frequent errors, most used
    tools and presets, trends (with Q72's requirement on logs).
12. **A table of what works without what**: without internet, an NVIDIA card, a local model,
    Telegram.
13. **Retention in one place of the settings**: how long logs, link pages, backups and
    transcripts are kept (today: link pages 30 days, the newest 14 backups).
14. **A version and "what's new"**: after an update the bot says what changed.
15. **Secret reminders**: the bot token and the API keys are checked as still valid, with a
    warning ahead of expiry.
16. **An export of knowledge to Markdown** (digests, notes, reports) into a folder Obsidian can
    open.

## Logging

`docs/logging.md` is binding. In short: a unit of work is a process
(`observe(process!("<area>.<name>", ids…), work)`) that logs one line when it ends; `msg`
is a fixed phrase and values are fields; a service's `main` is `logging::service`; nothing
private is ever logged, and the guard in `contracts/logging/guard.json` is a safety net, not
permission.

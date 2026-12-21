# Architecture — HomeDeck Server

What the system is made of and how data moves through it. The requirements behind each
part are in `SPEC.md`; the rules for writing code are in `conventions.md`.

## Data flow

```text
                Telegram (MTProto, the owner's account, READ ONLY)
                                     │
                           ┌─────────▼─────────┐
                           │ collector  (Rust) │──► /data/archive  (JSONL + media; the truth)
                           └─────────┬─────────┘                 │
                  ctl.collector.* ▲  │ evt.collector.status      │ polled via state.json
                  (request-reply) │  │                 ┌─────────▼─────────┐
                                  │  │                 │ indexer   (Rust)  │──► Postgres
                                  │  │                 └─────────┬─────────┘
                                  │  │   msg.* media.* link.*    │  ▲ enrich.done.*
                              ┌───┴──▼───────────────────────────▼──┴───────┐
                              │                NATS JetStream               │
                              └──┬──────────┬───────────┬──────────┬────────┘
                   transcriber (Rust)   vision (Py)  linker (Py)   enricher (Py)   analytics (Rust)
                   CrispASR on GPU      OCR, VLM     web, yt-dlp   embeddings,     dupes, threads,
                                                     (no DB)       relevance,      sketches, trends,
                                                                   topics          hot items
                                                  │
                              Postgres + pgvector, Valkey (cache)
                                                  │
              agent + MCP (Rust) ◄── tools ──┐   control-api (Rust) ◄──── HTTP ──── bot (Py), hdctl
              LiteLLM → Ollama / free APIs   │   scheduler, wake-up,                   │
                                             │   digests workflow                      ▼
                                             └── job.digest.* ─────────────► Bot API → owner's channel
```

## Storage in parts

The data is not tied to one disk (Q72 item 4). `config/storage.toml` is the registry of parts
(a folder with a number); for each of the archive, the backups and the exports exactly one part is
active. Every service reads the registry through `server_common::storage` (Python mirror
`homedeck_common.storage`); a registry that cannot be read is an error, never "one part", and a
part that is not online never causes a deletion. The collector copies the recent months into a new
part at `storage_switch`; the indexer reads sealed parts first, then the active one, and a row
belongs to the newest part that wrote it (`hd_part_number`, migration 0009); the transcriber and
vision resolve media through one function and leave a job waiting while its part is away; the
control API keeps the `storage_parts` table, backs up to the active part and reads every online
one. Host side: `deploy/storage.ps1`. Details: `storage-parts.md`.

## Principles (spec §4.2)

1. **The archive is the truth.** Only the collector writes it. `hdctl reindex` rebuilds
   Postgres, vectors and statistics from it without touching Telegram.
2. **One control API, thin clients.** The bot, `hdctl` and MCP call the control API and the
   agent's tools; every command exists once.
3. **Events with ack after write.** A redelivered event is harmless: consumers are
   idempotent, ids are deterministic where a fact may be emitted twice.
4. **A message goes through a model at most once.** Cheap processing for every message,
   expensive processing only for candidates (enrichment levels 0–5, spec §6.3).
5. **Contracts before code**: `server-common` (Rust) and `homedeck_common` (Python) mirror
   `contracts/`.
6. **The collector never writes to Telegram.** Only the bot publishes, with the Bot API.
7. **Chat and page text is data, not instructions.** The agent's tools only read; anything
   irreversible needs the owner's button.

## The bus

| Stream | Subjects | Kept | Consumers |
|---|---|---|---|
| `MSG` | `msg.ingested.<chat>`, `msg.edited.<chat>`, `msg.deleted.<chat>` | 14 d | enricher, analytics |
| `MEDIA` | `media.voice`, `media.video_note`, `media.audio`, `media.photo`, `media.document` | 30 d | transcriber, vision |
| `LINK` | `link.found` | 30 d | linker |
| `ENRICH` | `enrich.done.<kind>` | 7 d | indexer, analytics, enricher |
| `DIGEST` | `digest.draft|approved|published|rejected` | 90 d | bot, control-api |
| `ALERT` | `evt.alert.<level>` | 7 d | bot |
| `JOBS` | `job.digest.build|rewrite`, `job.reindex`, `job.reconcile`, `job.rollups`, `job.hot`, `job.topics`, `job.golden` | 7 d | agent, indexer, analytics, enricher |
| core | `ctl.collector.<cmd>`, `evt.collector.status`, `evt.heartbeat.<svc>`, `rpc.embed` | — | control-api, collector, enricher, agent |

Delivery: durable pull consumers, explicit ack, five attempts with pauses of 10 s, 1 min,
5 min and 30 min; then `failed_jobs` and a `job_failed` alert.

## Privacy by construction

- **Model calls**: `LlmClient` accepts only a `CheckedAlias`, which only `privacy::check` can
  make; a task touching a `local_only` chat gets `smart-local` (no cloud fallback in
  LiteLLM's configuration). A chat the database does not know yet counts as local only.
- **The spending guard** (Q73 item 9): `LlmClient` counts the tokens of every reply per alias
  and per the model that answered into `model_spending` (one atomic upsert, shared by the agent,
  the digests, the enricher and vision, so the total survives a restart), and before a call to
  a paid alias (`[spending] paid_aliases`) it refuses at the day's limit with a typed error.
  The step down is to the local twin, or from `smart` to `small` where no local model runs; a
  `local_only` chat never has a cloud alias to begin with, and a local alias is never limited. The control API's watch reads the same tables and raises the
  alerts. See `contracts/http/control-api.md` ("Spending") and the runbook.
- **Logs**: identifiers only, one shape for every service, a trace id across services
  (`docs/logging.md`); a guard redacts what slips through.
- **No local model, no model**: on a machine without one, `privacy::check` refuses a task
  touching a `local_only` chat (`LocalModelUnavailable`); it is never sent to a cloud alias.
  The agent and the digests do not even try: they leave such chats out before anything is
  loaded (the agent reads in the MCP door's mode), say how many were left out
  (`private_left_out`), and a question about private chats only gets a fixed answer and no
  model.
- **The linker** is on the `sandbox` network with NATS alone, as a NATS user that may only
  consume its own jobs and publish link results; it cannot reach Postgres or command the
  collector, and it refuses private and local addresses on every hop.
- **Invitation hashes** stay in `chats.toml`; the database keeps a hash of the reference
  and a display form with `+…`.
- **Published digests** carry no names, no verbatim quotes from private groups and only
  public message links; the builder enforces this on the model's output, not only in the
  prompt.

## Deployment

Docker Compose with profiles `core`, `ai`, `media`, `ops` (`deploy/compose.yaml`) and a GPU
overlay (`deploy/compose.gpu.yaml`). Ports are published on the Tailscale address only:
the control API (8080), the agent and MCP (8090), Uptime Kuma (3001), Dozzle (8888).
Postgres, NATS and Valkey live in Docker volumes (ext4 inside WSL, physically on `D:`); the
archive and configuration are bind mounts of `D:\homedeck-data`.

The control API is the only migrator and the only provisioner of streams; the other
services wait for it to be healthy. Nightly `pg_dump` is run by the control API itself
(it carries the Postgres client) rather than by a separate container.

## Machines

The same images and the same code run on two kinds of machine (Q71), chosen by a file of
`deploy/machines/` that `deploy/setup.ps1` copies into `.env`:

| | `nvidia.env` (ASUS TUF F16, RTX 3050 6 GB) | `cpu.env` (a PC without an NVIDIA card) |
|---|---|---|
| Compose files | `compose.yaml` + `compose.gpu.yaml` | `compose.yaml` |
| Speech | CrispASR on CUDA, under the GPU lock | CrispASR on the processor (`transcriber-cpu`) |
| Local model | Ollama (profile `local-llm`), `config.yaml` | none, `config.cloud.yaml` |
| `local_only` chats | summarised and classified locally | collected, indexed, searched; left out of answers and digests, which say so |

A third profile, `light.env`, is for a machine short of memory (8 GB or less, no card):
`setup.ps1 -Machine light`, or offered when `auto` finds under 12 GB and no card. It is the cpu
profile with `HOMEDECK_VISION=off` and lower limits. The vision service still runs, so nothing
is a silent gap: every picture and document job ends `skipped` in `message_media` with the
reason `vision is switched off on this machine (light mode)` (the media tool tells the agent
"this kind of attachment is not processed"). A skipped row is not retried when vision is turned
on again later; reset those rows to `pending` and replay the media events to catch up.

Every container has `mem_limit: ${MEM_<SERVICE>:-<default>}` in `compose.yaml`; a profile
overrides the ones that differ. Measured: the eight small services took 320 MB in all, the
enricher needs about 3 GB for bge-m3; the limits are ceilings (nats 256m, postgres 2g, the
Rust services 512m, the bot 384m, litellm 1536m, enricher 4g, transcriber 3g, vision 1g,
ollama 6g), sized for a 16 GB machine. `test_deploy_memory.py` checks that none is missing.

`server_common::machine` (and `homedeck_common.machine` for the Python services) tells a worker
what it has (threads, memory, the card, whether a local model runs); every value can be
overridden by an environment variable. `homedeck_common.privacy` carries the same decision
table as `server_common::privacy`: without a local model a `local_only` chat raises
`LocalModelUnavailableError`, and the caller skips and says so (the enricher keeps the vector
decision and leaves such a chat's texts out of topic prompts; vision stores the OCR text and
notes in the `error` column of the done row that no description was made). The enricher sizes
itself from the machine: torch threads leave two to the rest, and the batch of messages follows
the memory (`enricher/sizing.py`; `HOMEDECK_EMBED_THREADS` and `HOMEDECK_EMBED_BATCH` override). LiteLLM serves
`small` (cloud) beside `smart`; a request for `local-small` becomes `small` where no local
model runs, unless a `local_only` chat is involved.

The transcriber runs the engine with the threads it is given less two for the other services
(`TRANSCRIBER_THREADS` overrides) and `ggml-large-v3-turbo-q5_0.bin` as its general model, the
one both profiles name; it logs what it chose at start (`engine configured`).

## Retention

`[retention]` in `server.toml` is the one place that says how long data is kept (Q73 item 13).
Nothing irreversible happens on a default: the defaults are what was kept before, and a kind
that was never pruned is pruned only by a number the owner wrote (0 means for ever).

| Key | Default | Who acts on it |
|---|---|---|
| `backups`, `log_archives` | absent: `[backup] keep` (14), `keep_logs` (0 = all) | the backup job, as before; the new key wins |
| `link_pages_days` | 30 | the indexer sets `links.expires_at` this far ahead; the page is fetched again after it, never deleted |
| `transcripts_days` | 0 | the `retention` job clears `message_media.text` (and the search text derived from it) of voice, video notes and audio older than this and sets `error` to say why; the recording stays |
| `figures_days`, `reports_days`, `spending_days` | 0 | the `retention` job drops old `process_figures` and `storage_samples`, `system_reports`, `model_spending` and `model_chain_days` rows |

The `retention` job runs daily at 03:40 in the control API's scheduler (`server_db::retention`,
`control-api/src/pruning.rs`), logs one `control.job` line with the counts removed, and
touches neither the collected archive nor the messages. Raw container logs are rotated by
Docker (`compose.yaml`) and archived nightly; the archives are the log retention. A removed transcript also leaves `messages.aux_text`, `tsv` and the message's media embeddings in the same transaction (`hd_rebuild_aux`, migration 0008, shared with the indexer); a reindex of the same file keeps the row `done` with its reason, so it is not transcribed again.

## Decisions taken while writing the code

| Decision | Why |
|---|---|
| A separate Cargo workspace in `server/` | The desktop's network-isolation gate forbids network runtimes outside three crates; the server is network-native. Owner decision 2026-12-20. |
| The scheduler is our own, over `jiff` and Postgres, not `tokio-cron-scheduler` | Persistence and misfire policies live in the `schedules` table anyway; `jiff` is the workspace's time library and handles the owner's zone and DST; no chrono stack. |
| The model gateway is called with `reqwest` from `server-common`, not through `homedeck-ai-api` | That crate allows plain HTTP only to loopback, and `http://litellm:4000` is not loopback; widening its policy would loosen a desktop rule. |
| `knowledge-core` depends on `homedeck-knowledge` instead of extracting its pure modules | Extraction changes the desktop crate, which cannot be built and checked in this session. |
| Runtime sqlx queries only | A build needs neither a database nor offline query data. |
| `sqlx` 0.9.1, not 0.8 | 0.8's optional SQLite half links another `libsqlite3-sys` than homedeck's `rusqlite`; cargo allows one per lock. Every dynamic SQL string is marked `AssertSqlSafe` after reading what it interpolates. |
| Logging over `tracing` with our own JSON layer | One flat line per finished process with the fields of the processes around it, a trace id carried by bus and HTTP headers, settings re-read while running; Python writes the same shape. |
| Docker build cache mounts instead of cargo-chef | cargo-chef cannot skeletonise path dependencies outside the workspace root. |
| NATS users `svc` and `linker` | The service that reads the open web gets the narrowest permissions. |
| A chat added by invitation link is `local_only` by default | A private group is the case the flag exists for; the safe default. |
| `twox-hash` instead of `xxhash-rust` | The latter is BSL-1.0, outside the licence list. |

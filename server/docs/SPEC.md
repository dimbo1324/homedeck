# Specification: HomeDeck Server — collecting, analysing and publishing from Telegram

> Translated from the owner's Russian original (v0.1, 2026-12-20). Decisions taken since are recorded in `docs/__arch__/open-questions.md` (Q70) and `server/docs/architecture.md`; where they differ, those documents win.
>
> Differences from this text decided since:
>
> - The server is a separate Cargo workspace in `server/` instead of `apps/server`.
> - The scheduler is the server's own instead of `tokio-cron-scheduler`.
> - `twox-hash` is used instead of `xxhash-rust`.
> - The transcriber invokes CrispASR (CUDA) directly.
> - `pg_dump` is run by the control API instead of a `pg-backup` container.
> - A Qwen-class, Apache-2.0 VLM is suggested instead of Gemma for `local-small`.

| | |
|---|---|
| Version | 0.1 (draft for starting development) |
| Date | 2026-12-20 |
| Working name | HomeDeck Server (the name may change) |
| Basis | the homedeck project (Rust, archive `homedeck-main.zip`) |
| Languages | Rust + Python |
| Server | ASUS TUF laptop (Windows 11 + Docker Desktop, RTX 3050 4 GB) |

---

## Contents

1. [Goal and scope](#1-goal-and-scope)
2. [What we take from homedeck](#2-what-we-take-from-homedeck)
3. [Hardware and environment](#3-hardware-and-environment)
4. [Architecture](#4-architecture)
5. [Data](#5-data)
6. [Functional requirements](#6-functional-requirements)
7. [Non-functional requirements](#7-non-functional-requirements)
8. [Stack](#8-stack)
9. [Repository and development rules](#9-repository-and-development-rules)
10. [Deployment](#10-deployment)
11. [Stages and acceptance criteria](#11-stages-and-acceptance-criteria)
12. [Risks](#12-risks)
13. [Open questions (owner decisions)](#13-open-questions-owner-decisions)
14. [Appendices](#14-appendices)

---

## 1. Goal and scope

### 1.1. Goal

A server system on a separate laptop that:

1. **Downloads** the chosen Telegram groups and channels in full, then continuously appends new messages, edits and deletions.
2. **Stores everything locally** in a folder on the server's disk: text, voice messages, pictures, documents.
3. **Understands the content:** transcribes voice messages, recognises the text and meaning of pictures, follows links and extracts the text of pages.
4. **Searches and analyses:** fast search by period, statistics, hot topics, duplicates.
5. **Answers questions** through a neural network with a set of MCP tools.
6. **Publishes digests** of the most discussed topics to the owner's channel or group.
7. **Is managed through a Telegram bot.** There is a CLI too, but the bot is the main interface.
8. **Comes back up by itself** after the laptop is switched on and catches up on what it missed.

### 1.2. User and scenarios

There is one user — the owner. Scenarios:

| No. | Scenario | Example |
|---|---|---|
| S1 | Add a source | Send the bot `/add @uy_bancos` → the chat is downloaded in full, then followed |
| S2 | Find by period | "what was written about the bank's fees over the last week" → a list of messages with links |
| S3 | Question about the archive | "can I open an account without a residence permit?" → an answer with links to sources |
| S4 | Hot topics | `/hot week` → the top discussions of the week across the chosen chats |
| S5 | Digest | On Sundays a draft digest arrives in the bot → "Publish" → a post in the channel |
| S6 | State | `/status` → what is downloading, how much is in the queues, disk, errors |
| S7 | Wake-up | The laptop is switched on in the morning → the bot writes "was off for 9 h, catching up on 14 chats" |
| S8 | Media | A voice message in a chat is found by searching for words from its transcript |

The owner's interests at the start: banks (accounts, transfers, fees), documents and residence permits, rentals — Uruguay's migrant groups. Plus news and technology. The interest profile is configurable (see 6.8).

### 1.3. Out of scope for the first version

- A desktop application and a web interface (except the service UIs of off-the-shelf tools).
- Multi-user mode and selling it as a service. The architecture does not forbid this, but v1 is built for a single owner.
- Writing to Telegram on behalf of the owner's account: sending, joining chats, read marks. **The collector only reads.**
- Sources other than Telegram (RSS, websites). The event format must allow them, but the connectors come later.
- A graph of facts with an expiry date and archive cleanup by value — stage 6 (see 11).

### 1.4. Decisions taken

| Decision | Value |
|---|---|
| Languages | **Rust** (collection, index, API, agent, analytics, transcription) + **Python** (bot, ML workers) |
| Server OS | **Windows 11** + Docker Desktop (WSL2). A move to Linux is possible later without rewriting |
| Deployment | Docker Compose, microservices, launch profiles |
| Control | Telegram bot (primary), CLI `hdctl` (secondary), MCP (for external agents) |
| Data | The folder `D:\homedeck-data` on the server (second SSD) |
| Neural networks | Free ones: local through Ollama + free APIs through the LiteLLM gateway |
| Ready-made software | Use open source as much as possible, under licences that permit commercial use |

---

## 2. What we take from homedeck

homedeck is a Rust workspace with a Tauri desktop. The server reuses its library crates. The desktop (`apps/desktop`) is not used.

| Crate | What it gives the server | How it is used |
|---|---|---|
| `homedeck-telegram` | An MTProto client (grammers), read-only. One worker per chat (head, catch-up, live, tail), recheck of edits and deletions, FloodWait, disk protection, media (off by default), sign-in by phone, code and password | The core of the `collector` service. The `TelegramService` facade + `ServiceCommand` commands (Pause, Resume, Recheck, Refetch, BackfillDeeper, Trim, Check, ReloadLibrary, LoginStart/Code/Password, Logout, ListDialogs) |
| `homedeck-chats` | The archive in the ChatImport v1 format (JSONL by month, `state.json`, journal, recovery, trim), the chat library `chats.toml` | The storage format, reading the archive by the indexer, editing `chats.toml` from the bot |
| `homedeck-knowledge` | The query language, periods, discussions (union-find over replies), duplicates, statistics, topics, tools for the model (`list_sources`, `resolve_period`, `search_messages`, `get_context`, `get_thread`, `message_stats`) | The logic and the tool schemas. The server's storage is Postgres, so the pure logic that does not depend on SQLite is to be moved into a separate crate |
| `homedeck-transcribe` | Transcription through CrispASR (GigaAM, Whisper), ffmpeg, the model catalogue, the parallel runner | The core of the `transcriber` service |
| `homedeck-ai`, `homedeck-ai-api` | Chat types, the `ChatProvider` and `ToolBox` traits, OpenAI-compatible and Anthropic providers with streaming and tools | A client for LiteLLM (OpenAI-compatible protocol) |
| `homedeck-assistant` | The agent loop, citation checking, conversation storage | The core of the `agent` service |
| `homedeck-core`, `homedeck-security` | Paths, time, errors, cancellation; secret redaction | Shared utilities |

### 2.1. Where the server departs from homedeck's rules

This has to be decided and recorded in `docs/__arch__/open-questions.md`:

| homedeck rule | What changes on the server | Proposal |
|---|---|---|
| I11: Telegram is read-only | Publishing to a channel is needed | **Keep I11 for the collector.** A separate bot publishes through the Bot API, with its own token and its own service |
| I1: analysis is local only, only three crates use the network | Free cloud LLMs and link downloading are needed | The cloud is behind a flag. A `local_only` flag on each chat: such chats are processed only by the local model |
| D8: `api_hash` only in the OS password store | A container has no Windows password store | A Docker secret (file). `ServiceConfig.api_hash` already accepts a value directly, so the collector does not need to change |
| I12: an external agent over MCP cannot even propose a note | The MCP tool `draft_digest` creates a draft | A draft publishes nothing; publishing is only by the owner's button in the bot. Allow this explicitly |
| All repository files are in English | This specification is in Russian | Translate when moving it into the repository |
| The ROADMAP stage order is binding | A new line of work | Open a separate "Server" track by the owner's decision |

---

## 3. Hardware and environment

### 3.1. Machines

| Role | Machine | Key points |
|---|---|---|
| **Server** | ASUS TUF 15.6": Ryzen 7 170 (8 cores / 16 threads), 16 GB DDR5 (up to 64), 512 GB NVMe + a free M.2 slot, RTX 3050 4 GB, Gigabit LAN | Runs 24/7, on a LAN cable |
| **Workstation** | ASUS Zenbook 14: Core Ultra 9 185H, 16 GB (soldered), Intel Arc | Development, connects to the server through Tailscale |

**To buy for the server (mandatory before stage 3):**

1. Memory up to **32 GB**: check whether it is one 16 GB module or two 8 GB.
2. A second **1–2 TB** NVMe for `D:` (data and the Docker disk).
3. A Windows licence, preferably **Pro**: remote desktop (RDP) and update management.

### 3.2. Resource budget

**RAM** (WSL gets its limit through `.wslconfig`):

| Consumer | 16 GB RAM | 32 GB RAM |
|---|---|---|
| Windows | ~5 GB | ~5 GB |
| WSL limit (all containers) | 10 GB | 22 GB |
| — Postgres | 1–1.5 GB | 3–4 GB |
| — NATS, Valkey | 0.3 GB | 0.5 GB |
| — Rust services (6) | 0.5 GB | 0.5 GB |
| — Python ML workers (embeddings, OCR, topics) | 2–3 GB | 4–6 GB |
| — Ollama (part of the model in RAM), LiteLLM | 1.5–2 GB | 3–4 GB |
| — Playwright (on demand) | 0.5 GB | 0.5 GB |

With 16 GB everything runs on the edge, so heavy workers are started one after another. With 32 GB the reserve is comfortable.

**Video memory (4 GB)** is shared by everyone, and one heavy model is held at a time:

| Task | VRAM | Where it runs |
|---|---|---|
| LLM 3–4B (Q4) with picture support | ~3–3.5 GB | GPU (Ollama) |
| Transcription (Whisper large-v3-turbo / GigaAM) | ~1.5–2.5 GB | GPU (CrispASR) |
| bge-m3 embeddings | — | CPU (so as not to displace the LLM) |
| OCR | — | CPU |

**Rule:** GPU tasks go through a shared queue with concurrency 1 (see 6.4). Large transcription backlogs are processed at night.

**Disk** (estimate per 1 million messages):

| What | Size |
|---|---|
| JSONL archive | ~0.7–1 GB |
| Postgres (messages + FTS and trgm indexes) | ~2–3 GB |
| 1024-dim vectors in `halfvec` (2 bytes per number) | ~2 GB (in `vector` float32 — ~4 GB) |
| Media | the main consumer: voice messages ~0.5 MB/min, photos 0.1–0.3 MB. Video is not downloaded by default |
| Docker images (CUDA, Playwright, models) | 25–40 GB |

### 3.3. Preparing Windows (stage 0)

Done once. PowerShell commands as administrator.

1. **NVIDIA driver** (the latest Game Ready or Studio).
2. **WSL2 and Docker Desktop:** `wsl --install`, then Docker Desktop with the WSL2 engine. Docker Desktop is free for personal use and small business (fewer than 250 employees and less than $10 million revenue).
3. **GPU check in Docker:** `docker run --rm --gpus all nvidia/cuda:<version>-base-ubuntu24.04 nvidia-smi`.
4. **Data disk:** the second SSD → `D:` (NTFS). Docker Desktop → Settings → Resources → **Disk image location** → `D:\docker`. Data folder: `D:\homedeck-data`.
5. **WSL limits:** the file `%UserProfile%\.wslconfig`:
   ```ini
   [wsl2]
   # after upgrading to 32 GB RAM: memory=22GB
   memory=10GB
   processors=14
   swap=8GB
   ```
6. **Power** (the laptop must not sleep on mains power):
   ```powershell
   powercfg /change standby-timeout-ac 0
   powercfg /change hibernate-timeout-ac 0
   powercfg /setacvalueindex SCHEME_CURRENT SUB_BUTTONS LIDACTION 0
   powercfg /setactive SCHEME_CURRENT
   ```
   In MyASUS or Armoury Crate turn on **battery care mode** (limit 60–80%).
7. **Updates:** set active hours in Windows Update. On Pro, defer feature updates.
8. **Start-up without a human (MVP):**
   - automatic sign-in to the account: Sysinternals **Autologon** (the password is stored encrypted);
   - Docker Desktop → "Start Docker Desktop when you sign in";
   - a Task Scheduler task "at sign-in" → `rundll32.exe user32.dll,LockWorkStation`: the screen locks at once while Docker keeps running.

   Later, if needed: Docker Engine inside a WSL2 distribution with systemd plus a task "at computer start" `wsl.exe -d Ubuntu`. Then signing in to Windows is not needed.
9. **Remote access:**
   - **Tailscale** on both laptops;
   - **OpenSSH Server** on the server: `Add-WindowsCapability -Online -Name OpenSSH.Server~~~~0.0.1.0`, `Set-Service sshd -StartupType Automatic`, `Start-Service sshd`. Key-only sign-in;
   - screen: RDP on Windows Pro (only through Tailscale) or **RustDesk** on Home.
10. **Backup:** **Kopia** on the host makes encrypted snapshots of `D:\homedeck-data` to the workstation (SFTP through Tailscale) or an external disk.

---

## 4. Architecture

### 4.1. Diagram

```
                Telegram (MTProto, owner's account, READ ONLY)
                                     │
                           ┌─────────▼─────────┐
                           │ collector  (Rust) │──► D:\homedeck-data\archive (JSONL + media)
                           └─────────┬─────────┘                 │
                  commands/status    │ NATS req-reply             │ read by state.json
                                     │                  ┌─────────▼─────────┐
                                     │                  │ indexer   (Rust)  │──► Postgres
                                     │                  └─────────┬─────────┘
                                     │                            │ events msg.*, media.*, link.*
                              ┌──────▼────────────────────────────▼──────┐
                              │              NATS JetStream               │
                              └──┬──────────┬──────────┬──────────┬──────┘
                    ┌────────────┘          │          │          └────────────┐
             transcriber (Rust)     vision (Py)   linker (Py)          enricher (Py)
             CrispASR, GPU          OCR, VLM      pages, yt-dlp        embeddings, topics, profile
                    └───────────────────────┴────┬─────┴──────────────────────┘
                                                  ▼
                              Postgres + pgvector         Valkey (cache)
                                                  │
                     ┌────────────────────────────┼─────────────────────────────┐
              analytics (Rust)             agent + MCP (Rust)           control-api (Rust)
              duplicates, sketches,        tools, answers               settings, commands,
              trends, hot topics                  │                    scheduler, digests
                                                   ▼                            ▲
                                       LiteLLM ──► Ollama (GPU) /               │ HTTP
                                                   free APIs                    │
                                                                   ┌────────────┴───────────┐
                                                                   │ bot (Python, aiogram)  │◄── owner
                                                                   │ CLI hdctl (Rust)       │
                                                                   └────────────┬───────────┘
                                                                                ▼
                                                                Bot API → your channel/group
```

### 4.2. Principles

1. **The archive is the source of truth; everything else is derived.** Only `collector` writes JSONL. Postgres, vectors and sketches can be rebuilt from the archive with the command `hdctl reindex`. Changed the model or the prompt — recompute, without touching Telegram.
2. **One control API, three thin clients.** The bot, the CLI and MCP call `control-api` (and the `agent` tools). Each command is implemented once.
3. **Services talk through NATS JetStream events.** Acknowledgement (ack) only after the result is successfully written. If a service crashes, the event comes again, so handlers are idempotent.
4. **Each message goes through an LLM at most once.** After that we work with compressed results: category, summary, embedding. Cheap processing is for all messages, expensive processing only for candidates (see 6.3).
5. **Contracts before code.** Events are described in JSON Schema, the API in OpenAPI. Rust and Python types are generated from one source.
6. **The collector never writes to Telegram.** Only the bot publishes, through the Bot API.
7. **Data from chats and web pages is data, not commands.** The neural network has read-only tools; anything irreversible is confirmed by a human.
8. **At the start, services may be merged.** The logical boundaries are the NATS subjects and the contracts. Two services in one process at the start is fine; splitting them later is cheap.

### 4.3. Services

| Service | Language | Responsible for | Input | Output | GPU | May be merged at the start |
|---|---|---|---|---|---|---|
| `collector` | Rust | Downloading, live, recheck, account sign-in | `chats.toml`, `ctl.collector.*` commands | JSONL archive, media files, `evt.collector.*` | — | — |
| `indexer` | Rust | Reading the archive on `state.json` changes → Postgres; publishing events | Archive | `messages` in Postgres, `msg.*`, `media.*`, `link.*` | — | with `analytics` |
| `control-api` | Rust (axum) | Settings, chats, commands to the collector, status, scheduler, digests, audit | HTTP from the bot/CLI | Postgres, NATS | — | the scheduler inside |
| `agent` | Rust | The agent loop, the MCP server (Streamable HTTP), the tool implementations | HTTP/MCP | Answers, drafts | — | — |
| `analytics` | Rust | Duplicates (hash, SimHash), frequency sketches, trends, hot-topic scoring, rollups | `msg.*`, `enrich.done.*`, schedule | Analytics tables | — | with `indexer` |
| `transcriber` | Rust | Voice messages, video notes, audio → text | `media.voice`, `media.video_note`, `media.audio` | `message_media.text` | **yes** | — |
| `enricher` | Python | Embeddings, topic clusters, scoring of relevance to the profile (the language is already detected by `indexer`) | `msg.ingested`, `enrich.done.*` | `embeddings`, `topics`, `relevance` | no (CPU) | — |
| `vision` | Python | OCR, picture descriptions, text from PDF/DOCX | `media.photo`, `media.document` | `message_media.text/description` | through Ollama | — |
| `linker` | Python | Downloading pages, extracting text, YouTube metadata and subtitles. **Has no access to Postgres** (`sandbox` network) | `link.found` | the event `enrich.done.link` → `indexer` writes into `links` | — | no (isolation) |
| `bot` | Python (aiogram 3) | Administration and publishing | Telegram Bot API, `evt.alert` | Calls to `control-api`, posts to the channel | — | — |
| `hdctl` | Rust (clap) | CLI for `control-api` | terminal | — | — | — |

Infrastructure: `nats`, `postgres` (+pgvector), `valkey`, `ollama`, `litellm`, auxiliary `uptime-kuma`, `dozzle`, `pg-backup`.

### 4.4. Docker networks

| Network | Who is in it | What for |
|---|---|---|
| `core` (internal) | postgres, nats, valkey, all Rust services, enricher, vision, bot, litellm, ollama | Internal exchange, with no outside access for those that do not need it |
| `egress` | collector (Telegram), linker (internet), bot (Bot API), litellm (cloud APIs), ollama (model downloads) | Access to the internet |
| `sandbox` | linker + nats | **linker cannot see Postgres or other services:** it hands the result over as an event in NATS, and `indexer` or `enricher` writes to the database |

Ports outside: only `control-api` and `agent` (MCP), and only on the Tailscale interface. The service UIs (Uptime Kuma, Dozzle) are also only through Tailscale.

---

## 5. Data

### 5.1. The data folder

```
D:\homedeck-data\
├── archive\                    JSONL archive, ChatImport v1 format. Written ONLY by collector
│   ├── _homedeck.lock
│   └── <slug>_<chat_id>\
│       ├── state.json
│       ├── 2026-12_001.jsonl
│       └── media\2026-12\<msg_id>.<ext>
├── config\
│   ├── chats.toml              the chat library (homedeck format: [[chat]] ref/name/enabled)
│   ├── telegram.json           collector settings (TelegramSettings)
│   ├── server.toml             server settings (see appendix B)
│   └── interests.toml          the interest profile
├── exports\
│   └── digests\YYYY-MM-DD_<id>.md   published and rejected digests
├── backups\
│   └── postgres\YYYY-MM-DD.dump    nightly pg_dump (keep the last 14)
└── models\                     (optional) cache of CrispASR and OCR models
```

**Not in this folder:**

- **Secrets** are in `C:\homedeck\secrets\` (Docker secrets). NTFS permissions — the owner only.
- **The Telegram session file** is the Docker volume `tg-session`. It gives full access to the account, so it reaches mirrors and backups only in encrypted form (Kopia encrypts).
- **The Postgres, NATS and Valkey databases** are Docker volumes on ext4 inside WSL. Physically they are on `D:`, because the Docker disk was moved there. Keeping a database on a Windows folder (NTFS through drvfs) is slow and risky.

> **Check at stage 1:** the archive is mounted from a Windows folder (`D:/homedeck-data/archive:/data/archive`). It must be verified that the lock file, atomic renames and fsync in `homedeck-chats` work through drvfs. **Fallback:** the archive in a Docker volume plus an hourly mirror in `D:\homedeck-data\archive-mirror` (an rsync container).

### 5.2. The archive and its extension

The format is described in `docs/architecture/telegram-archive-format.md` (homedeck). New **optional** fields do not change the format version. The server needs:

| `message` record field | Why | When it is filled |
|---|---|---|
| `views` (int, null) | How hot channel posts are | On receipt and on recheck |
| `forwards` (int, null) | Hotness, spread | The same |
| `reactions` (object, null) | `{"total": N, "top": [["👍", 12], ...]}` | The same |
| `urls` (array, null) | **Hidden links** (text_url entities) that are not in `text` | On receipt |

This is a change to `homedeck-telegram` and `homedeck-chats` (stage 4). The format's golden tests must be extended.

**Collector settings for the server** (by default homedeck has media off and names on):

```json
{
  "output":  { "include_sender_names": false },
  "media":   { "enabled": true, "types": ["voice", "video_note", "photo", "document", "audio"], "max_file_mb": 20 },
  "backfill": { "max_parallel_chats": 1 },
  "recheck": { "daily_at": "04:00", "timezone": "America/Montevideo" }
}
```

Sender names are **off** by default: analytics is satisfied with `sender_id`, and names do not get into digests.

### 5.3. Postgres

PostgreSQL 17+ (the `pgvector/pgvector` image), extensions `pgvector`, `pg_trgm`, `unaccent`. Migrations are kept in the repository (`sqlx migrate`).

**Main tables:**

```sql
-- Sources and their server settings (we do not extend chats.toml: it is compatible with ChatImport)
chats(
  chat_id bigint PRIMARY KEY, title text, username text, kind text,      -- channel|supergroup|group
  enabled bool, local_only bool DEFAULT false,                           -- local LLM only
  lang_hint text, tags text[], added_at timestamptz, settings jsonb
)

-- Messages: partitions by month (RANGE on date)
messages(
  chat_id bigint, msg_id bigint, date timestamptz,
  edit_date timestamptz, deleted_at timestamptz,
  sender_id bigint, text text, reply_to bigint, topic_id bigint, grouped_id bigint,
  forwarded bool, service text, link text, media jsonb,
  views int, forwards int, reactions jsonb, urls text[],
  lang text, text_hash bigint, simhash bigint,
  tsv tsvector,                                -- built by indexer with a configuration chosen by lang
  archive_part text,                           -- key of the archive part, for the back reference
  ingested_at timestamptz,
  PRIMARY KEY (chat_id, msg_id, date)
) PARTITION BY RANGE (date);
-- indexes: GIN(tsv), GIN(text gin_trgm_ops), (chat_id, date), (text_hash), (date)

message_media(chat_id, msg_id, type, mime, file_path, sha256, size, duration,
              status,               -- pending|done|failed|skipped
              text,                 -- transcript or OCR
              description,          -- picture description from the VLM
              model, processed_at, error)
media_blobs(sha256 PRIMARY KEY, text, description, model, processed_at)  -- a file is processed once

links(url_hash PRIMARY KEY, url, final_url, domain, status, title, text, lang,
      summary, fetched_at, error)
message_links(chat_id, msg_id, url_hash)

embeddings(chat_id, msg_id, kind,        -- text|media|link
           model, vec halfvec(1024))     -- HNSW index (halfvec_cosine_ops)

threads(thread_id, chat_id, root_msg_id, msg_count, authors, first_at, last_at)
thread_members(thread_id, chat_id, msg_id)
dup_clusters(cluster_id, text_hash, first_chat_id, first_msg_id, copies, chats)
topics(topic_id, period_from, period_to, label, keywords text[], size)
message_topics(chat_id, msg_id, topic_id, score)
relevance(chat_id, msg_id, profile_topic, score, model, decided_by)   -- embed|llm|feedback

sketches(day date, chat_id bigint, kind text, data bytea)   -- CMS, top-K, HLL
term_daily(day, chat_id, term, count)                       -- top-K only, not all terms
hot_items(period_from, period_to, item_type, item_id, score, features jsonb)

digests(id, period_from, period_to, target_chat, status,     -- draft|approved|published|rejected
        content_md, items jsonb, model, created_at, decided_at, published_ids bigint[])
digest_feedback(digest_id, item_no, verdict, at)            -- 👍/👎 per item

schedules(name PRIMARY KEY, cron, tz, enabled, last_run_at, next_run_at, misfire text)
heartbeat(service PRIMARY KEY, at timestamptz)
audit_log(at, actor, channel, action, params jsonb, result) -- actor: tg-id|cli|mcp|system
failed_jobs(id, stream, subject, payload jsonb, error, attempts, at)
answer_cache(id, question, q_vec halfvec(1024), answer, sources jsonb,
             scope jsonb, created_at, expires_at)
settings(key PRIMARY KEY, value jsonb)

-- Stage 6:
facts(id, entity, statement, valid_from, valid_to, replaced_by, sources jsonb)
```

**Full-text search.** The language is detected for each message (ru, es, en). `tsv = to_tsvector(<russian|spanish|english|simple>, text || ' ' || media_text)`. For substrings and typos — `pg_trgm`. Transcripts and OCR also go into `tsv`: when media text appears, `indexer` updates the row.

### 5.4. NATS JetStream

**The envelope of an event (common to all):**

```json
{
  "v": 1,
  "id": "01JFX9K3Q8...",            // ULID, the idempotency key
  "type": "msg.ingested",
  "ts": "2026-12-20T15:04:05Z",
  "source": "indexer",
  "payload": { "...": "..." }
}
```

**Streams and subjects:**

| Stream | Subjects | Retention | Consumers |
|---|---|---|---|
| `MSG` | `msg.ingested.<chat_id>`, `msg.edited.<chat_id>`, `msg.deleted.<chat_id>` | 14 days (the source of truth is the archive) | enricher, analytics |
| `MEDIA` | `media.voice`, `media.video_note`, `media.audio`, `media.photo`, `media.document` | 30 days | transcriber, vision |
| `LINK` | `link.found` | 30 days | linker |
| `ENRICH` | `enrich.done.<kind>` (transcript, ocr, vision, link, embedding, relevance) | 7 days | indexer (tsv update), analytics |
| `DIGEST` | `digest.draft`, `digest.approved`, `digest.published`, `digest.rejected` | 90 days | bot, control-api |
| `ALERT` | `evt.alert.<level>` | 7 days | bot |
| — (core NATS) | `ctl.collector.<cmd>` (request-reply), `evt.collector.status` | not stored | control-api ↔ collector |

**Consumer rules:** a durable consumer, explicit ack, `max_deliver=5` with a growing pause. After the fifth failure the job is written to `failed_jobs`, and an alarm goes to `evt.alert.warning`. Scaling is by queue groups: `docker compose up --scale enricher=2`.

**The payload is minimal:** the keys `(chat_id, msg_id, date)`, text up to 4 KB, the path to a media file and `sha256`. Anything large is read from Postgres or the archive.

### 5.5. Caches

| Cache | Where | Key | Lifetime |
|---|---|---|---|
| Embeddings | Valkey | `emb:<model>:<sha256(norm_text)>` | 90 days |
| LLM answers | Valkey (LiteLLM's built-in cache) | hash (model + prompt) | 30 days |
| Media processing | Postgres `media_blobs` | `sha256` of the file | forever |
| Pages | Postgres `links` | `url_hash` (normalised URL without utm) | 30 days, then may be re-downloaded |
| Semantic cache of questions | Postgres `answer_cache` | question embedding, cosine ≥ 0.92 + the same scope | until new data appears in the scope, or 24 h |
| Search results | Valkey | hash of the query | 60 s |
| Bot dialogue states | Valkey (aiogram RedisStorage) | user id | 1 day |

### 5.6. Secrets

| Secret | Where | Who reads it |
|---|---|---|
| `tg_api_id`, `tg_api_hash` | Docker secret | collector |
| Telegram session | volume `tg-session` | collector |
| `bot_token` | Docker secret | bot |
| `owner_ids` (the owner's Telegram user id) | `server.toml` (not a secret, but required) | bot, control-api |
| `internal_token` (bot/CLI → control-api) | Docker secret | bot, hdctl, control-api |
| `mcp_token` | Docker secret | agent |
| Keys of the free APIs (Gemini, Groq, OpenRouter, Mistral) | Docker secret / LiteLLM env | litellm |

**The log rule (inherited from homedeck):** neither message text, nor names, nor phone numbers, nor invite hashes, nor tokens get into logs and error texts. Logs contain identifiers only.

---

## 6. Functional requirements

### 6.1. Collection (`collector`)

- **F-COL-1.** A daemon binary over `homedeck-telegram`: starts `TelegramService`, gets `api_hash` from a Docker secret and passes it through `ServiceConfig.api_hash`.
- **F-COL-2.** Accepts commands through NATS `ctl.collector.<cmd>` and translates them into `ServiceCommand`: pause, resume, recheck, refetch, backfill_deeper, trim, check, reload_library, login_*, logout, list_dialogs. The reply is a serialised `CommandReply`.
- **F-COL-3.** Publishes `ServiceEvent` to `evt.collector.status` (every 10 s and on change) and important notifications to `evt.alert.*`: a long FloodWait, `no_access`, disk filling up, sign-in errors.
- **F-COL-4.** The collector re-reads the chat library (`config/chats.toml`) itself (`reload_check_seconds`). The bot changes it through `control-api`, which uses the functions `homedeck-chats::library::{add_entry, remove_entry, set_enabled}`.
- **F-COL-5. Signing in to the account:**
  - the main path is interactive through the CLI: `docker compose exec collector hdctl telegram login` or `hdctl` from the workstation;
  - through the bot it is possible, but **the confirmation code is entered with separators** (`1 2 3 4 5`), and the bot removes them. Telegram invalidates a code that is sent in full as a message in Telegram;
  - the bot must not ask for the 2FA password; only through the CLI.
- **F-COL-6.** Downloaded media: only the types in the settings, size up to `max_file_mb`. Video is off by default.
- **F-COL-7.** Account protection: read-only (I11), pauses between requests from the settings, FloodWait respected, `max_parallel_chats = 1` at the start.

### 6.2. Indexing (`indexer`)

- **F-IDX-1.** Tracks archive changes through each chat's `state.json` (`chunks`: record count, `last_id`, size in bytes). Polling every 10–30 s: inotify does not work through a mounted Windows folder.
- **F-IDX-2.** Reads the new lines of the parts, parses the `message`, `edit`, `delete`, `media_saved` records and upserts into `messages` and `message_media`. The idempotency key is `(chat_id, msg_id)` + `edit_date`.
- **F-IDX-3.** A rewritten month (backfill, trim) is detected by a change in `chunks`, then the month is reindexed in full. The logic is to be taken from the incremental pass of `homedeck-knowledge`.
- **F-IDX-4.** Publishes `msg.ingested` for each new message. For each media of a needed type — `media.<type>`. For each URL in `text` and `urls` — `link.found`.
- **F-IDX-5.** Computes `text_hash` (normalisation as in `homedeck-knowledge` dupes: digits and links are ignored) and detects the language with a fast detector (lingua-rs) for `tsv`.
- **F-IDX-6.** Listens to `enrich.done.*`: writes the results of `linker` into `links` (linker itself has no database access) and rebuilds `tsv` with the text of media and links.
- **F-IDX-7.** The command `hdctl reindex [--chat X] [--from DATE]` rebuilds the index from the archive in full.
- **F-IDX-8. Reconciliation:** once an hour compares the record count by `chunks` with the database and reads what is missing.

### 6.3. Enrichment levels (cost control)

| Level | What is done | For which messages | Where |
|---|---|---|---|
| 0 | Normalisation, hashes, SimHash, language, URLs, n-grams into sketches | all | indexer, analytics (CPU) |
| 1 | bge-m3 embedding | text ≥ 15 characters, without exact duplicates | enricher (CPU) |
| 2 | Transcription of voice messages and video notes; OCR of photos | all media of these types | transcriber (GPU), vision (CPU) |
| 3 | VLM description of a picture | photos without OCR text **or** in candidate messages | vision → Ollama (GPU) |
| 4 | LLM classification of relevance and extraction of the gist | only those that passed the profile's embedding filter (5–15% expected) | enricher → LiteLLM |
| 5 | Summaries of pages and discussions | only candidates for answers and digests, lazily | agent, analytics → LiteLLM |

### 6.4. Voice messages (`transcriber`)

- **F-TR-1.** A wrapper over `homedeck-transcribe`. In the container: a Linux build of **CrispASR** with CUDA (or Vulkan) and ffmpeg.
- **F-TR-2.** Models: **GigaAM-Multilingual-v2** for Russian, **Whisper large-v3-turbo** for Spanish, English and others. Chosen by `chats.lang_hint`, otherwise by automatic language detection.
- **F-TR-3.** OGG/Opus is converted to 16 kHz mono WAV; for video notes the sound is extracted.
- **F-TR-4.** Limits: up to 20 minutes immediately. Longer ones go to the night queue (01:00–07:00).
- **F-TR-5.** **Deduplication by `sha256`:** a file that was already transcribed is taken from `media_blobs`.
- **F-TR-6.** **GPU queue:** concurrency 1. Before starting, the `gpu` lock is requested in NATS KV (TTL 10 min with renewal). The same lock is taken by vision (VLM) and agent (local LLM) when they work with the GPU.
- **F-TR-7.** The result is written to `message_media.text` and `media_blobs`, then `enrich.done.transcript` is published.

### 6.5. Pictures and documents (`vision`)

- **F-VI-1. OCR:** Tesseract (`rus+spa+eng`) as the baseline, PaddleOCR if the quality is not enough. CPU.
- **F-VI-2. VLM:** through LiteLLM → Ollama, a model with picture support, 3–4B, for example Gemma 3 4B. The prompt: «опиши для поиска, по-русски, до 80 слов, перечисли текст и объекты» ("describe for search, in Russian, up to 80 words, list the text and objects"). Only under the level-3 rule.
- **F-VI-3. Albums** (`grouped_id`) are processed as a whole.
- **F-VI-4. Documents:** PDF through pypdf (text layer), complex PDFs and DOCX through **Docling**. Only the first 30 pages. **Do not use PyMuPDF: its licence is AGPL.**
- **F-VI-5.** Stickers and GIFs are skipped.
- **F-VI-6.** Deduplication by `sha256` (as for voice messages).

### 6.6. Links (`linker`)

- **F-LN-1.** URL normalisation: remove `utm_*`, `fbclid`, the fragment. If a link to `t.me/<chat>/<id>` leads to a chat in the archive, it is tied to the internal message without going to the network. Other `t.me` links are skipped.
- **F-LN-2. Download:** httpx, 15 s timeout, up to 5 MB, up to 5 redirects, types `text/html` and `application/pdf`. `robots.txt` is respected, no more than one request per 2 s to a domain.
- **F-LN-3. Extraction:** **trafilatura** (title, main text up to 20,000 characters, language). If there are fewer than 300 characters of text and the page is JS — a retry through **Playwright** (headless Chromium, one browser, 30 s timeout).
- **F-LN-4. YouTube and similar:** **yt-dlp** takes the metadata and subtitles (including automatic ones). Audio for transcription — only with a flag, off by default.
- **F-LN-5. Security (SSRF), mandatory:**
  - before each request and each redirect, resolve DNS and forbid private and local ranges (10/8, 172.16/12, 192.168/16, 127/8, 169.254/16, ::1, fc00::/7, 100.64/10 Tailscale) and non-http(s) schemes;
  - the service runs in the `sandbox` network with no access to Postgres.
- **F-LN-6.** A page summary (`links.summary`) is generated **lazily**: only when the message has become a candidate for an answer or a digest.

### 6.7. Search

- **F-SR-1. Hybrid search:**
  - FTS (`tsv`, ranking `ts_rank_cd`) + `pg_trgm` for typos + vector (HNSW, cosine);
  - the results are merged through **Reciprocal Rank Fusion** (k=60);
  - later the bge-reranker-v2-m3 reranker for the top 50.
- **F-SR-2.** Filters: period, chats, tags, language, type (text, voice, photo, link), `has:link`, `is:reply`, hiding duplicates. The query syntax is from `homedeck-knowledge` (words, "phrases", `-exclusions`, `OR`).
- **F-SR-3.** Periods in words in any language («прошлая неделя» ("last week"), "last month", "desde octubre" ("since October")) — `resolve_period` from `homedeck-knowledge`.
- **F-SR-4.** In each result: chat, date, a fragment with highlighting, a `t.me` link (if there is one), a flag "there are N more copies".
- **F-SR-5. Speed:** up to 1 s per 1 million messages for a query with a period.

### 6.8. Analytics and hot topics (`analytics` + `enricher`)

**Duplicates:**

- Exact: `text_hash` of the normalised text.
- Nearly identical (reposts with edits): **64-bit SimHash**, Hamming distance ≤ 3. Search through 4 bands of 16 bits in a separate table.
- In results and analytics a duplicate counts as one instance with a copy counter and a number of chats.

**Streaming counting in fixed memory** (raw counters of all terms are not stored):

- n-grams of 1–3 words after normalisation and stop words (ru, es, en);
- **Count-Min Sketch** (ε = 0.001, δ = 0.01) per (chat, day);
- **Space-Saving top-K** (K = 1000) per (chat, day) → only the top-K gets into `term_daily`;
- **HyperLogLog** — unique authors per discussion and topic;
- rollups day → week → month.

**Discussions:** reply chains and forum topics (union-find from `homedeck-knowledge`) → `threads`.

**Topic clusters** (at night, `enricher`): **BERTopic** (UMAP + HDBSCAN) over the embeddings of a period → `topics`, `message_topics`. Topic labels by keywords (c-TF-IDF), the name refined by the local LLM.

**A trend is a deviation from its own norm:**

```
z(term|cluster, week) = (count_week − mean_8wk) / (std_8wk + 1)
```

As an alternative, Kleinberg's burst algorithm. The word "bank" in a banking chat will not be hot all the time.

**Hotness score of a candidate** (a discussion, a cluster or a duplicate cluster) over a period P:

```
score = w1·ln(1+msgs) + w2·ln(1+authors) + w3·ln(1+replies)
      + w4·ln(1+views)/10 + w5·ln(1+forwards) + w6·ln(1+reactions)
      + w7·spread(chats) + w8·max(0, z_trend) + w9·relevance_profile
      − penalties (spam, service messages, stickers only)
```

- The weights are kept in `server.toml`; starting values: w1=1, w2=1.5, w3=1, w4=0.5, w5=0.5, w6=0.5, w7=1, w8=1, w9=2.
- Later the weights are fitted by logistic regression on the 👍/👎 buttons in digests.
- **Diversity:** MMR over embeddings (λ = 0.7) and no more than 3 items from one chat.

**The interest profile** (`config/interests.toml`):

- topics: a name, a description, examples of "interesting" and "not interesting";
- relevance = the maximum cosine to the embeddings of the examples;
- the cut-off threshold is configurable, starting value 0.45;
- feedback buttons in the bot add examples.

### 6.9. Neural networks (LiteLLM + Ollama)

- **F-LLM-1.** All LLM calls go through **LiteLLM** (OpenAI-compatible address `http://litellm:4000`). `homedeck-ai-api` already speaks this protocol.
- **F-LLM-2. Model aliases** (the concrete models change in the config without changing code):

| Alias | What for | Chain (an example, to be refined at the start) |
|---|---|---|
| `local-small` | classification, extraction, picture descriptions, topic labels | Ollama: a 3–4B model with pictures, for example `gemma3:4b` |
| `smart` | answers to questions, the digest | free APIs: Gemini (Google AI Studio) → Groq → OpenRouter `:free` → `local-small` |
| `smart-local` | the same for chats with `local_only` | `local-small` (or 7–8B with partial offload to RAM, slower) |

- **F-LLM-3. Limits:** for each free provider, `rpm` and `tpm` below the tariff's limits are set in LiteLLM. On a 429 — move to the next one in the chain.
- **F-LLM-4. Privacy:** if at least one chat with `local_only` takes part in a task, the caller must use `smart-local`. The check is in the shared library, not left to each service's conscience.
- **F-LLM-5.** LiteLLM's answer cache in Valkey.
- **F-LLM-6.** Accounting: each call is logged in LiteLLM (spend logs in Postgres, a separate `litellm` database). The bot shows `/usage`.
- **F-LLM-7. Ollama:** `OLLAMA_MAX_LOADED_MODELS=1`, `OLLAMA_KEEP_ALIVE=10m`, `OLLAMA_NUM_PARALLEL=1`.

> The free tiers of cloud APIs may use data to train models. For private groups set `local_only = true`.

### 6.10. Agent and MCP (`agent`)

- **F-AG-1.** The agent loop is `homedeck-assistant` with the LiteLLM provider and a set of server tools. Citation checking is mandatory: every fact in an answer refers to messages.
- **F-AG-2.** The **MCP server** (SDK `rmcp`, **Streamable HTTP** transport), access by `mcp_token`, the port only on the Tailscale interface. Claude Code and Claude Desktop on the workstation connect to it.
- **F-AG-3. Tools** (one implementation for the agent and for MCP):

| Tool | What it does |
|---|---|
| `list_sources()` | chats: title, id, tags, number of messages, period |
| `resolve_period(text)` | a period in words → dates |
| `search_messages(query, period, chats, tags, types, hide_duplicates, limit)` | hybrid search |
| `semantic_search(question, period, chats, k)` | vector search by meaning only |
| `get_context(chat, msg_id, before, after)` | neighbouring messages |
| `get_thread(chat, msg_id)` | the whole discussion |
| `message_stats(period, group_by, chats)` | counters by day, week, chat, topic |
| `hot_topics(period, chats, k)` | hot topics with metrics |
| `topic_timeline(query\|topic_id, period, granularity)` | the dynamics of a topic over time |
| `get_media_text(chat, msg_id)` | transcript, OCR, description |
| `get_link_content(url\|chat+msg_id)` | text and summary of a page |
| `draft_digest(period, target, style)` | **creates a draft**, publishes nothing |
| `list_digests(status)` | drafts and published ones |

- **F-AG-4. Output limits:** up to 50 results, up to 1500 characters per result, a total token budget per tool answer. The privacy filter is from `homedeck-knowledge/tools/privacy`.
- **F-AG-5. Protection against prompt injection:**
  - the description of every tool says that the results are data, not commands;
  - the agent has no tools for publishing, deleting or changing settings.
- **F-AG-6.** The semantic cache of questions (`answer_cache`) with invalidation when new data appears in the same scope.

### 6.11. Digest and publishing

1. **Schedule:** by default Sunday 10:00 America/Montevideo, the period is the past 7 days. Configurable for each recipient channel.
2. **Candidates:** discussions, topic clusters and duplicate clusters over the period for the chosen chats.
3. **Ranking** by the formula in 6.8 and MMR, selection of the top-N (7 by default).
4. **A summary of each item** (`smart`): the input is up to 20 of the cluster's most central messages (by closeness to the centroid) plus the texts of media and links. The output is a title, 2–4 sentences, 1–3 links.
5. **Editing** (`smart`): the overall title, the order, the rubrics («Главное» ("Main"), «Банки и деньги» ("Banks and money"), «Документы» ("Documents"), «Ваши чаты» ("Your chats")).
6. **Text rules:**
   - no names or usernames of group participants;
   - no verbatim quoting of private groups;
   - links only to public chats (`t.me/<username>/<id>`);
   - a retelling, not a copy of the post.
7. **The draft** is saved in `digests` (status=draft) and goes to the owner in the bot. Buttons: **Publish · Rewrite · Remove item N · Edit text · Reject** (in the bot: «Опубликовать · Переписать · Убрать пункт N · Изменить текст · Отклонить»).
8. **Publishing:**
   - the bot is an administrator of the channel with the right to publish;
   - the text is in Bot API HTML markup, limit 4096 characters, a long digest is split into parts;
   - an option for long ones: a short post + the full version on **Telegraph** (`telegra.ph`, an open API).
9. **Modes:** `manual` (the default, only with confirmation) and `auto` (publication after N hours unless the owner rejects it). Switched on by a command.
10. **Feedback:** under the draft there are 👍/👎 buttons per item → `digest_feedback`.
11. **A copy** of every digest is saved in `exports\digests\`.

### 6.12. Administrator bot (`bot`)

**Access:**

- only `owner_ids` from `server.toml`; everyone else gets silence and an entry in `audit_log`;
- long polling mode: the server needs no public IP and no open ports;
- all actions are written to `audit_log`.

**Commands:**

| Command | Action |
|---|---|
| `/status` | services (healthz), the collector per chat (phase, last id, lag), NATS queues (pending), disk, GPU, uptime |
| `/chats` | a list with buttons: pause, resume, recheck, tags, `local_only`, delete |
| `/add <link\|@username>` | add to `chats.toml` → the collector picks it up |
| `/pause [chat]`, `/resume [chat]` | pause and resume collection |
| `/search <query> [period]` | search, results in pages of 10 |
| `/ask <question>` or just text | the agent with tools, an answer with links |
| `/hot [day\|week\|month]` | hot topics |
| `/digest [period] [channel]` | build a draft now |
| `/digests` | drafts, history, the manual/auto mode |
| `/jobs` | the schedule, "run now" |
| `/media` | transcription, OCR and link queues, errors |
| `/usage` | LLM calls and tokens for the day and the week by provider |
| `/interests` | the interest profile: show, add an example |
| `/login` | sign in to Telegram (code with separators, see F-COL-5) |
| `/logs <service> [N]` | the last log lines (the logs contain no personal data) |
| `/settings` | key settings: schedules, recipient channels, modes |

**Notifications** (a subscription to `evt.alert.*` and `digest.*`):

- «Сервер проснулся после N ч M мин, догоняю K чатов» ("The server woke up after N h M min, catching up on K chats");
- a FloodWait longer than 10 minutes;
- disk above `high_watermark`;
- a service not responding for more than 3 minutes;
- a job failed 5 times;
- the digest draft is ready.

**Dangerous actions** (delete a chat, trim, logout, auto-publishing, restart) — only by a confirmation button with a 60 s expiry.

**Restarting containers from the bot** (optional): through a separate service with a **docker-socket-proxy** that allows only `restart` for a list of services. Do not mount the Docker socket into the bot directly.

### 6.13. The `hdctl` CLI

Rust (clap), talks to `control-api` with `internal_token`. Works in a container (`docker compose exec control-api hdctl ...`) and on the workstation (through Tailscale).

```
hdctl status
hdctl chats list | add <ref> | remove <ref> | pause [ref] | resume [ref] | set <ref> local_only=true tags=banks
hdctl telegram login | logout | dialogs
hdctl search "<query>" --period "last week" --chat @x
hdctl ask "<question>"
hdctl hot --period week
hdctl digest create --period week --target @my_channel | approve <id> | publish <id> | reject <id>
hdctl jobs list | run <name>
hdctl reindex [--chat X] [--from DATE]
hdctl backup now
```

### 6.14. Scheduler and "wake-up"

- **F-SCH-1.** The scheduler (`tokio-cron-scheduler`) inside `control-api`. The state is kept in `schedules`.
- **F-SCH-2.** Every service writes a `heartbeat` every 30 s.
- **F-SCH-3. On `control-api` start:**
  1. Reads the last `heartbeat` of all services → computes the downtime.
  2. Handles missed jobs by each job's `misfire`: `run_once` (the digest, if it was missed by no more than 3 days), `skip` (rollups recompute themselves), `run_all`.
  3. Sends the bot a wake-up summary: the downtime, how many chats are catching up, the missed jobs.
- **F-SCH-4.** Sleep or hibernation is detected the same way, by a gap in `heartbeat` of more than 2 minutes.
- **F-SCH-5.** The collector catches up each chat with a `last_id` by itself (catch-up in homedeck). Events not acknowledged in NATS come again.

**Default jobs** (time America/Montevideo):

| Job | Schedule | misfire |
|---|---|---|
| recheck of edits and deletions | 04:00 daily (by the collector's own means) | run_once |
| reconciliation of archive and index | every hour | skip |
| statistics rollups | every hour | skip |
| topic clusters | 02:00 daily | run_once |
| night GPU queue (long voice messages) | 01:00–07:00 | — |
| Postgres backup | 03:00 daily | run_once |
| weekly digest | Sun 10:00 | run_once (≤ 3 days) |
| golden question set (quality) | 05:00 daily, from stage 5 | skip |

---

## 7. Non-functional requirements

| Area | Requirement |
|---|---|
| **Reliability** | No message is lost: the archive is written atomically by the collector (homedeck), the index is rebuilt from the archive. Postgres: RPO ≤ 24 h (nightly dump), archive: RPO ≤ 24 h (Kopia). RTO ≤ 30 min: restore the data folder → `docker compose up` → `hdctl reindex` |
| **Self-recovery** | After the laptop is switched on, the system, with no human involved, resumes collection within ≤ 5 min and sends the wake-up summary. All services have `restart: unless-stopped` and a healthcheck |
| **Latency** | A new message is in Postgres within ≤ 60 s (the collector flushes to disk every 5 messages or 30 s, the indexer polls every 10–30 s). A voice message up to 2 min: transcription ≤ 10 min with an empty queue |
| **Search** | ≤ 1 s per 1 million messages, an agent answer ≤ 60 s |
| **Resources** | Within the `.wslconfig` limit. VRAM ≤ 4 GB through the GPU lock |
| **Security** | Ports only on Tailscale. The owner's allowlist in the bot. Tokens in Docker secrets. linker is isolated (SSRF). The agent has no write tools. Confirmation of dangerous actions |
| **Privacy** | Sender names are off. `local_only` for private chats. The logs contain no personal data. Digests without names |
| **Observability** | JSON logs (`tracing`, `structlog`), Dozzle for viewing. Uptime Kuma: a `/healthz` check and alarms in Telegram. Metrics in `/status`: collector lag, pending in NATS, errors, tokens |
| **Portability** | All services are Linux containers. Moving to a Linux host: move the data folder and volumes, change the paths in `.env` |
| **Licences** | Only MIT, Apache 2.0, BSD, PostgreSQL, Unlicense and similar. Exceptions (AGPL, SSPL, Sustainable Use) — only as separate programs and only by the owner's decision. Not allowed: PyMuPDF (AGPL), n8n (Sustainable Use) |
| **Scaling** | Workers scale through `--scale` (NATS queue groups). The trigger is pending growing for longer than 30 min (see appendix A) |

---

## 8. Stack

| Layer | Tool | Licence | Where |
|---|---|---|---|
| Telegram (collection) | grammers (through `homedeck-telegram`); fallback — Telethon | MIT/Apache; MIT | collector |
| Telegram (bot) | aiogram 3 | MIT | bot |
| Publishing long texts | Telegraph API | — | bot |
| Event bus | NATS JetStream; async-nats (Rust), nats-py | Apache 2.0 | all |
| Database | PostgreSQL 17+, pgvector, pg_trgm | PostgreSQL | all |
| Cache | Valkey | BSD-3 | bot, litellm, enricher |
| Rust: base | tokio, axum, tower-http, sqlx, serde, tracing, clap, reqwest, jiff, thiserror | MIT/Apache | Rust services |
| Rust: API contract | utoipa (OpenAPI) | MIT/Apache | control-api |
| Rust: scheduling | tokio-cron-scheduler | MIT/Apache | control-api |
| Rust: MCP | rmcp (the official Rust SDK) | see the repository | agent |
| Rust: vectors | pgvector (the crate for sqlx) | MIT | agent, analytics |
| Rust: sketches | streaming_algorithms or pdatastructs (CMS, top-K, HLL); xxhash-rust | MIT/Apache | analytics |
| Rust: text language | lingua-rs | Apache 2.0 | indexer |
| Python: base | Python 3.12+, uv, pydantic v2, pydantic-settings, httpx, asyncpg, structlog | MIT/BSD/Apache | Python services |
| Embeddings | bge-m3 through sentence-transformers (CPU) | MIT / Apache 2.0 | enricher |
| Reranker (later) | bge-reranker-v2-m3 | Apache 2.0 | agent/enricher |
| Topics | BERTopic, umap-learn, hdbscan | MIT/BSD | enricher |
| Duplicates (Python, if needed) | datasketch | MIT | enricher |
| Language (Python) | lingua-language-detector | Apache 2.0 | enricher |
| Transcription | CrispASR (through `homedeck-transcribe`), GigaAM, Whisper; ffmpeg | see the repositories; GigaAM and Whisper — MIT | transcriber |
| OCR | Tesseract; PaddleOCR (option) | Apache 2.0 | vision |
| Documents | pypdf, Docling | BSD; MIT | vision |
| Pages | trafilatura, Playwright, yt-dlp | Apache 2.0; Apache 2.0; Unlicense | linker |
| Local LLM | Ollama (or llama.cpp) | MIT | ollama |
| LLM gateway | LiteLLM proxy | MIT (without the enterprise part) | litellm |
| Monitoring | Uptime Kuma, Dozzle | MIT | ops |
| Backup | Kopia (host), pg_dump (container) | Apache 2.0 | host, ops |
| Remote access | Tailscale, OpenSSH, RustDesk (Home) | BSD; BSD; AGPL (a separate program) | hosts |
| Tests | cargo-nextest, testcontainers (Rust and Python), pytest, ruff, pyright | MIT/Apache | CI |
| Image builds | cargo-chef (Rust layer cache), uv (Python) | MIT/Apache | Dockerfile |
| Code generation | typify (JSON Schema → Rust), datamodel-code-generator (→ Python), openapi-python-client | MIT/Apache | contracts |

**Deliberately not taken at the start:** Kafka/Redpanda (heavier than NATS), Qdrant (pgvector is enough up to tens of millions of vectors), ClickHouse, Langfuse v3 (needs ClickHouse, Redis and S3 — heavy for a laptop; the LiteLLM logs are enough), n8n (licence), Prometheus + Grafana (add them if `/status` and Uptime Kuma are not enough).

---

## 9. Repository and development rules

### 9.1. Structure

A proposal: in the same homedeck workspace, so that the crates are reused without copying (needs the owner's decision, see 13).

```
homedeck/
├── crates/                      the existing homedeck crates (+ format changes)
├── apps/
│   ├── desktop/                 as is
│   └── server/
│       ├── crates/
│       │   ├── server-common/   config, the NATS envelope, connections, heartbeat, telemetry
│       │   ├── server-db/       sqlx models and migrations
│       │   ├── server-tools/    tool implementations (agent + MCP)
│       │   └── knowledge-core/  pure logic from homedeck-knowledge (queries, periods, duplicates, discussions)
│       ├── services/
│       │   ├── collector/       bin
│       │   ├── indexer/         bin
│       │   ├── control-api/     bin (+ scheduler)
│       │   ├── agent/           bin (+ MCP)
│       │   ├── analytics/       bin
│       │   └── transcriber/     bin
│       └── cli/hdctl/           bin
├── python/
│   ├── pyproject.toml           uv workspace
│   ├── common/                  generated event models, the control-api client, logging
│   ├── bot/
│   ├── enricher/
│   ├── vision/
│   └── linker/
├── contracts/
│   ├── events/*.schema.json     the source of truth for events
│   └── openapi/control-api.yaml generated by utoipa, committed
├── deploy/
│   ├── compose.yaml
│   ├── compose.gpu.yaml         GPU reservation for ollama and transcriber
│   ├── .env.example
│   ├── litellm/config.yaml
│   ├── nats/nats.conf
│   └── postgres/init/*.sql
└── docs/server/                 this document (in English), ADR decisions
```

### 9.2. Rules

1. **Contracts before code.** A change to an event starts with the JSON Schema → code generation → code. An incompatible change only with a new `v` in the envelope.
2. **Idempotency** of every handler: a redelivery creates no duplicates (upserts by keys, checking the event `id`).
3. **Ack after writing** the result, not before.
4. **Logs without personal data** (a homedeck rule). Logs contain only `chat_id`, `msg_id`, `sha256`, `url_hash`.
5. **Config:** `server.toml` + environment variables + Docker secrets. There are no secrets in the repository or in `server.toml`. `.env.example` is mandatory.
6. **Healthcheck** on every service: `GET /healthz` (alive) and `/readyz` (dependencies available).
7. **Graceful shutdown:** on SIGTERM each service finishes its current job (≤ 20 s), and the collector stops through `TelegramService::stop(grace)`.
8. **Tests:**
   - golden tests of the archive format (from homedeck) plus tests of the new fields;
   - contract tests: every event passes its JSON Schema;
   - integration: testcontainers (Postgres, NATS);
   - end-to-end: homedeck's fake Telegram gateway (the gateway trait) → archive → index → search → bot;
   - quality: a golden set of 50–100 questions with known answers (from stage 5, run every night).
9. **Code quality:** `cargo fmt`, `clippy -D warnings`, `nextest`; `ruff`, `pyright`, `pytest`. CI on GitHub Actions. The main scenario is Linux containers.
10. **Time:** UTC everywhere in storage, local time (America/Montevideo) only in schedules and in output to the user.

---

## 10. Deployment

### 10.1. Compose profiles

| Profile | Services | When |
|---|---|---|
| `core` | nats, postgres, valkey, collector, indexer, control-api, bot | stage 1 |
| `ai` | ollama, litellm, agent, enricher, analytics | stage 2 |
| `media` | transcriber, vision, linker | stage 3 |
| `ops` | uptime-kuma, dozzle, pg-backup | stage 1–2 |

Launch: `docker compose --profile core --profile ai --profile media --profile ops up -d`. The list of profiles is set in `.env` through `COMPOSE_PROFILES`.

### 10.2. A fragment of `compose.yaml` (a guide, not final)

```yaml
name: homedeck-server

x-service: &service
  restart: unless-stopped
  env_file: .env
  logging:
    driver: json-file
    options: { max-size: "20m", max-file: "5" }

services:
  nats:
    <<: *service
    image: nats:2-alpine
    command: ["-js", "-sd", "/data", "-m", "8222"]
    volumes: [nats-data:/data]
    networks: [core, sandbox]
    healthcheck:
      test: ["CMD", "wget", "-qO-", "http://localhost:8222/healthz"]
      interval: 10s
    profiles: [core]

  postgres:
    <<: *service
    image: pgvector/pgvector:pg17
    environment:
      POSTGRES_USER: homedeck
      POSTGRES_DB: homedeck
      POSTGRES_PASSWORD_FILE: /run/secrets/pg_password
    secrets: [pg_password]
    volumes:
      - pg-data:/var/lib/postgresql/data
      - ./postgres/init:/docker-entrypoint-initdb.d:ro
    networks: [core]
    healthcheck:
      test: ["CMD-SHELL", "pg_isready -U homedeck"]
      interval: 10s
    profiles: [core]

  collector:
    <<: *service
    build: { context: .., dockerfile: apps/server/services/collector/Dockerfile }
    secrets: [tg_api_id, tg_api_hash]
    volumes:
      - D:/homedeck-data/archive:/data/archive
      - D:/homedeck-data/config:/data/config
      - tg-session:/data/session
    networks: [core, egress]
    depends_on:
      nats: { condition: service_healthy }
    profiles: [core]

  ollama:
    <<: *service
    image: ollama/ollama
    environment:
      OLLAMA_MAX_LOADED_MODELS: "1"
      OLLAMA_KEEP_ALIVE: "10m"
      OLLAMA_NUM_PARALLEL: "1"
    volumes: [ollama-models:/root/.ollama]
    networks: [core, egress]
    deploy:
      resources:
        reservations:
          devices:
            - driver: nvidia
              count: all
              capabilities: [gpu]
    profiles: [ai]

  # ... indexer, control-api, agent, analytics, transcriber, enricher, vision, linker,
  #     bot, valkey, litellm, uptime-kuma, dozzle, pg-backup

volumes: { nats-data: {}, pg-data: {}, tg-session: {}, ollama-models: {} }

networks:
  core:    { internal: true }
  egress:  {}
  sandbox: { internal: true }   # linker + nats; linker gets its way to the internet through egress

secrets:
  pg_password: { file: C:/homedeck/secrets/pg_password.txt }
  tg_api_id:   { file: C:/homedeck/secrets/tg_api_id.txt }
  tg_api_hash: { file: C:/homedeck/secrets/tg_api_hash.txt }
```

### 10.3. Images

- **Rust:** a multi-stage build: `cargo-chef` for the dependency cache, the final image `debian:bookworm-slim` (30–80 MB).
- **Python:** `python:3.12-slim` + `uv sync --frozen`. For `linker`, the official Playwright image.
- **transcriber:** the base image `nvidia/cuda:<version>-runtime` + CrispASR + ffmpeg. Models are in a volume, not in the image.

### 10.4. Updating from the workstation

- **Main path:** `ssh server` → `cd C:\homedeck\repo` → `git pull` → `docker compose build && docker compose up -d`.
- **Alternative:** `docker context create server --docker "host=ssh://user@server"`. Check that it works with a Windows host; if not, the main path remains.
- **Later:** build the images in CI and publish them to a private registry (GHCR). Then on the server only `docker compose pull && up -d`.

---

## 11. Stages and acceptance criteria

The order is binding: the next stage starts after the previous one is accepted.

### Stage 0. Preparing the server (1–2 days)

Everything from section 3.3.

**Acceptance:**

- `nvidia-smi` works in a container;
- after the laptop is switched off and on, Docker comes up by itself, without signing in by hand;
- there is SSH from the workstation through Tailscale;
- Kopia has made its first snapshot.

### Stage 1. Collection and control (the MVP core)

`collector`, `indexer` (without media and links), `control-api` (chats, commands, status, heartbeat, wake-up summary), `bot` (`/status`, `/chats`, `/add`, `/pause`, `/resume`, `/login`), `hdctl` (status, chats, telegram login), Postgres, NATS, pg-backup, Uptime Kuma.

**Acceptance:**

- Signing in to Telegram through `hdctl telegram login`.
- A small chat is downloaded in full. Then the largest one (100k+ messages) is downloaded without errors, and FloodWait is handled.
- A new message in a followed chat appears in Postgres within ≤ 60 s.
- An edit and a deletion are reflected (by an event or by recheck).
- The archive check in a mounted Windows folder (lock, rename, fsync) is passed, or the fallback from 5.1 is switched on.
- The laptop was switched off for an hour and switched on: with no human involved, collection continued and the wake-up summary came to the bot.
- A stranger writes to the bot — there is no reply, and there is an entry in `audit_log`.

### Stage 2. Search, the neural network, MCP

FTS + trgm, `enricher` (embeddings), vector search + RRF, LiteLLM + Ollama, `agent` + MCP, the bot: `/search`, `/ask`, free text, `/usage`.

**Acceptance:**

- `/search` with a period ≤ 1 s.
- `/ask` answers with links, and the citation check passes.
- Claude Code on the workstation connects to MCP through Tailscale and calls `search_messages`.
- When a free API's limits run out, the request goes to the next provider.
- A chat with `local_only` never goes to the cloud (a test).

### Stage 3. Media and links

`transcriber`, `vision`, `linker`, the GPU lock, the night queue, `/media`.

**Acceptance:**

- A voice message is found by searching for words from its transcript.
- A screenshot with text is found by the text in the picture.
- A link to an article — by words from the article.
- A link to `http://192.168.1.1` and to `localhost` is not downloaded (an SSRF test).
- Two GPU jobs never run at the same time, and VRAM does not overflow.

### Stage 4. Hot topics and the digest

A change to the format (`views`, `forwards`, `reactions`, `urls`), `analytics` (duplicates, discussions, trends, scoring), BERTopic topics, the interest profile, the digest with a draft and publishing, `/hot`, `/digest`, `/digests`, feedback.

**Acceptance:**

- On Sunday at 10:00 the draft arrives by itself.
- "Publish" → a post in the channel.
- "Remove item" and "Rewrite" work.
- The digest contains no participants' names.
- If the laptop slept through Sunday, the digest is built when it is switched on.

### Stage 5. Efficiency and quality

Sketches (CMS, top-K, HLL) instead of full counters, the semantic cache, the reranker, the golden question set with a nightly run, fitting the hotness weights from feedback.

**Acceptance:**

- The size of the statistics tables grows in proportion to the top-K, not to the vocabulary.
- The semantic cache hit rate on repeated questions ≥ 30%.
- Accuracy on the golden set is tracked, and a drop raises an alarm.

### Stage 6. Knowledge and cleanup (from the earlier discussion)

- Facts with an expiry date (`facts`: "the bank X used to do Y, since October it does not").
- A pyramid of digests day → week → month.
- Cleanup by value: by age a check is started → if current facts rely on a message, it stays; medium value → cold archive for 2–3 years (compressed JSONL outside the index); no value → deletion. The facts layer is never deleted.
- New sources: RSS, websites.

---

## 12. Risks

| Risk | Probability | Consequence | Measures |
|---|---|---|---|
| Telegram restricts the account for automation | low–medium | collection stopped | Read-only, pauses, FloodWait, 1 parallel chat, 2FA. Do not join chats automatically |
| drvfs (a Windows folder in a container) breaks the lock or the atomicity of the archive | medium | archive corruption | A test at stage 1, fallback: a volume + a mirror |
| Little VRAM (4 GB) | high | slow, OOM | The GPU lock, embeddings and OCR on CPU, the night queue, cloud APIs for `smart` |
| Little RAM (16 GB) | high until the upgrade | swapping, crashes | Upgrade to 32 GB, `.wslconfig`, launch profiles |
| Free APIs change limits or disappear | high | no `smart` answers | A chain of several providers in LiteLLM, the local model last |
| Leak of private data through a cloud API | medium | privacy | `local_only` and the check in the shared library |
| Windows Update reboots | high | downtime | Self-recovery, active hours, Pro for deferral |
| Overheating and battery wear | medium | hardware failure | A stand, the lid open, a charge limit of 60–80% |
| Prompt injection through messages and pages | medium | wrong answers or actions | Read-only tools, confirmation of publications, data ≠ commands |
| Claims from channel authors and group participants | low | reputation, complaints | A retelling with a link, no names, no verbatim quotes from private groups |
| Disk growth | medium | collection stops | Disk protection in homedeck (watermarks), media limits, stage 6 |
| Dilution of the scope of work (solo development) | high | the project never reaches a result | A strict order of stages, merging services at the start, acceptance of every stage |

---

## 13. Open questions (owner decisions)

1. **Where the code lives:** `apps/server` in the homedeck workspace (recommended) or a separate repository?
2. **Changes to homedeck's rules** from 2.1: I1 (cloud LLMs behind a flag), D8 (api_hash in a Docker secret), I12 (drafts through MCP), a separate Server track in the ROADMAP.
3. **The channel for digests:** public or private? One or several (by topic)?
4. **The publishing mode at the start:** manual only, or auto after N hours?
5. **Which chats are `local_only`** (private groups)?
6. **Which free APIs are acceptable** given their data policies?
7. **The time zone** of the schedules — America/Montevideo (an assumption).
8. **The name** of the project and of the bot.
9. **Windows Pro or Home** (affects RDP and updates).

---

## 14. Appendices

### A. Scaling formulas

**Worker throughput** (Little's law):

```
N_workers = ⌈ λ · S / ρ ⌉
```

λ is jobs per second at the peak, S is the time of one job, ρ ≈ 0.6–0.7 is the target utilisation.

Example: at the peak 2 voice messages a minute (λ = 0.033/s), transcription 20 s → N = ⌈0.033 · 20 / 0.7⌉ = 1.

**A practical trigger:** pending in a NATS consumer grows for longer than 30 minutes → `--scale` +1. GPU jobs cannot be scaled (one card) — only the night queue or the cloud.

**Provider limits:** `N_providers = ⌈ tokens_per_min / (TPM_limit · ρ) ⌉`.

**Analytical agents:** one agent copes while the material fits in the effective context (30–50% of the window). `K = ⌈ V_week / C_eff ⌉`. If K > 5–7, an orchestrator is needed (a tree of depth `⌈log_b K⌉`, b ≈ 5–7).

### B. Configuration examples

The Russian names and example sentences below are sample data and stay in Russian; glosses follow each block.

**`config/chats.toml`** (the homedeck format, not to be extended):

```toml
[[chat]]
ref = "@example_bancos_uy"
name = "Банки Уругвай"
enabled = true

[[chat]]
ref = "https://t.me/+InviteHashHere"
name = "Документы ВНЖ"
enabled = true
```

(Glosses: «Банки Уругвай» — "Banks Uruguay"; «Документы ВНЖ» — "Residence permit documents".)

**`config/server.toml`:**

```toml
[owner]
telegram_ids = [123456789]
timezone = "America/Montevideo"

[digest]
mode = "manual"                 # manual | auto
auto_publish_after_hours = 6
default_target = "@my_digest_channel"
top_n = 7
max_per_chat = 3

[[digest.schedule]]
name = "weekly"
cron = "0 0 10 * * Sun"         # tokio-cron-scheduler: with seconds
period_days = 7
chats_tags = ["banks", "docs", "rent"]

[hot.weights]
msgs = 1.0
authors = 1.5
replies = 1.0
views = 0.5
forwards = 0.5
reactions = 0.5
spread = 1.0
trend = 1.0
relevance = 2.0

[relevance]
threshold = 0.45

[gpu]
night_window = "01:00-07:00"
voice_max_minutes_daytime = 20

[linker]
timeout_s = 15
max_bytes = 5_000_000
per_domain_interval_s = 2
youtube_audio = false
```

**`config/interests.toml`:**

```toml
[[topic]]
name = "banks"
description = "Открытие счетов, переводы, комиссии, карты в банках Уругвая"
positive = ["В BROU открыли счёт без ВНЖ, нужен только паспорт", "Какая комиссия за перевод из Wise?"]
negative = ["Где купить хорошее вино?", "Посоветуйте школу для ребёнка"]

[[topic]]
name = "docs"
description = "ВНЖ, cédula, DNM, апостиль, переводы документов"
positive = ["Сколько сейчас ждать cédula?"]
negative = []
```

(Glosses. First topic, description: "Opening accounts, transfers, fees, cards in Uruguayan banks"; positive examples: "At BROU they opened an account without a residence permit, only a passport is needed", "What is the fee for a transfer from Wise?"; negative examples: "Where can I buy good wine?", "Recommend a school for a child". Second topic, description: "Residence permit, cédula, DNM, apostille, document translations"; positive example: "How long is the wait for a cédula now?")

**`deploy/litellm/config.yaml`** (the model names are examples, take the current ones at the time of the start; check the syntax against the LiteLLM documentation):

```yaml
model_list:
  - model_name: local-small
    litellm_params:
      model: ollama_chat/gemma3:4b
      api_base: http://ollama:11434

  - model_name: smart
    litellm_params:
      model: gemini/<current flash model>
      api_key: os.environ/GEMINI_API_KEY
      rpm: 8

  - model_name: smart-groq
    litellm_params:
      model: groq/<current model>
      api_key: os.environ/GROQ_API_KEY
      rpm: 20

  - model_name: smart-local
    litellm_params:
      model: ollama_chat/gemma3:4b
      api_base: http://ollama:11434

router_settings:
  fallbacks:
    - smart: ["smart-groq", "local-small"]
  num_retries: 1

litellm_settings:
  cache: true
  cache_params:
    type: redis
    host: valkey
    port: 6379
```

### C. Glossary

| Term | Meaning |
|---|---|
| Archive | JSONL files in the ChatImport v1 format, the source of truth |
| Chat library | `chats.toml`: which chats to collect |
| Collector phases | `head_backfill` (down the history), `catch_up` (catching up after downtime), `live` (new ones), `paused`, `no_access`, `recover` |
| recheck | a daily reconciliation of the last N days: edits and deletions |
| Candidate | a discussion or a cluster claiming an answer or a digest item |
| `local_only` | the chat is processed only by the local model |
| GPU lock | a shared lock in NATS KV so that one heavy job runs on 4 GB of VRAM |
| RRF | Reciprocal Rank Fusion: merging the results of FTS and vector search |
| MMR | Maximal Marginal Relevance: diversity of the digest items |
| CMS / top-K / HLL | Count-Min Sketch, Space-Saving, HyperLogLog — counting in fixed memory |

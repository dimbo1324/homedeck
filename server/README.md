# HomeDeck Server

A server for one owner, running 24/7 on a separate laptop (Windows 11 + Docker Desktop on
WSL2, an RTX 3050 with 4 GB), that:

1. **collects** chosen Telegram groups and channels in full, then follows new messages,
   edits and deletions — reading only, never writing to Telegram;
2. **keeps everything locally**: a JSONL archive in ChatImport's format is the source of
   truth; Postgres, vectors and statistics are derived and can be rebuilt from it;
3. **understands the content**: voice messages transcribed on the GPU, text and meaning of
   pictures, the text behind links, embeddings and topics;
4. **searches and analyses**: hybrid search over periods, statistics, hot topics, duplicates;
5. **answers questions** through a language model with read-only tools, also over MCP;
6. **publishes digests** of the most discussed topics to the owner's channel — only after
   the owner presses a button;
7. is **run from a Telegram bot** (and a CLI, `hdctl`);
8. **comes back by itself** after the laptop is switched on, and catches up.

It reuses the library crates of homedeck — the collector (`homedeck-telegram`), the archive
format (`homedeck-chats`), the query language and periods (`homedeck-knowledge`),
transcription (`homedeck-transcribe`) — without the desktop application.

> **State (2026-12-20):** the Rust workspace builds and its unit tests run; the first start
> of the whole stack and its end-to-end check are in progress.

## Documents

| Document | What it holds |
|---|---|
| [docs/SPEC.md](docs/SPEC.md) | The specification: goals, data, requirements, stages, acceptance |
| [docs/architecture.md](docs/architecture.md) | The services, the bus, the data flow, the deployment |
| [docs/conventions.md](docs/conventions.md) | How code here is written (binding) |
| [docs/logging.md](docs/logging.md) | How every process is logged, and how to log more |
| [contracts/](contracts/) | Event schemas and HTTP contracts |
| [deploy/](deploy/) | Compose files, Dockerfiles, configuration examples |

## Services

| Service | Language | Does |
|---|---|---|
| `collector` | Rust | Downloads and follows the chats of `chats.toml` (only reads Telegram) |
| `indexer` | Rust | Archive → Postgres; emits message, media and link events |
| `control-api` | Rust | Settings, chats, collector commands, status, scheduler, wake-up, digests workflow |
| `agent` | Rust | The answering loop, the tools, the MCP server |
| `analytics` | Rust | Duplicates, discussions, streaming counters, trends, hot items |
| `transcriber` | Rust | Voice, video notes and audio → text (GPU) |
| `enricher` | Python | Embeddings, relevance to the interests profile, topic clusters |
| `vision` | Python | OCR, picture descriptions, text from PDF and DOCX |
| `linker` | Python | Pages, YouTube metadata and subtitles (isolated: no database) |
| `bot` | Python | The owner's interface and the publisher of digests |
| `hdctl` | Rust | The command line over the control API |

Infrastructure: NATS JetStream, Postgres 17 with pgvector, Valkey, Ollama, LiteLLM, and for
operations Uptime Kuma, Dozzle and a Docker socket proxy.

## Running it

```powershell
# one time: picks the machine profile (NVIDIA card or not), writes deploy\.env, creates the
# data folder, the secrets folder and the internal secrets, and says what is left to fill in
powershell -ExecutionPolicy Bypass -File server\deploy\setup.ps1

cd server\deploy
docker compose up -d --build    # the compose files and profiles come from .env

# sign in to Telegram (the code is sent to your Telegram app)
docker compose exec control-api hdctl telegram login
```

The order of work is binding (spec §11): stage 0 (the server prepared), stage 1 (collection
and control), stage 2 (search, model, MCP), stage 3 (media and links), stage 4 (hot topics
and digests), stage 5 (efficiency and quality), stage 6 (knowledge and clean-up).

## Licences

Only MIT, Apache-2.0, BSD, PostgreSQL, ISC, Zlib, Unicode and similar in what is linked or
imported (`deny.toml` of the repository root; the same list for Python). Programs used as
separate processes are allowed beside that: ffmpeg, CrispASR. Not used: PyMuPDF (AGPL),
n8n, Redis ≥ 7.4.

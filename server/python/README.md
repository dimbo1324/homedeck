# HomeDeck Server: Python services

A `uv` workspace (`pyproject.toml`) with Python 3.12, `pydantic` v2, `structlog`, `asyncio`
throughout, `ruff` and `pyright` (strict).

| Member | Package | Role | Start |
|---|---|---|---|
| `common/` | `homedeck_common` | contracts (events, HTTP), bus, database, health, heartbeat, GPU lock, URL rules | library |
| `bot/` | `homedeck_bot` | the owner's Telegram bot: administration, digests, alerts | `python -m homedeck_bot` |
| `enricher/` | `homedeck_enricher` | embeddings, topics, relevance (written separately) | `python -m homedeck_enricher` |
| `vision/` | `homedeck_vision` | OCR, pictures, documents (written separately) | `python -m homedeck_vision` |
| `linker/` | `homedeck_linker` | page fetching, no database access (written separately) | `python -m homedeck_linker` |

Services never import each other; shared code goes in `homedeck_common`. The contracts it
mirrors are the Rust ones in `crates/server-common/src/` (`events.rs`, `subjects.rs`, `api.rs`,
`ctl.rs`, `config.rs`, `env.rs`, ...): field names are identical, and a contract change lands
on both sides in one commit.

## Working with the workspace

```powershell
cd server/python
uv sync                       # creates .venv with every member (no uv.lock is committed yet)
uv run ruff check . ; uv run ruff format --check .
uv run pyright
uv run pytest
```

## How a service starts

Every service follows the skeleton in `docs/conventions.md`: logging, environment and
`server.toml`, Postgres (if on the `core` network), the bus, the health server (`/healthz`,
`/readyz` on `HOMEDECK_HTTP_ADDR`), the heartbeat (every 30 s), then the work loops, until
SIGTERM; each service finishes within 20 s. Settings come from environment variables named as
in `env.rs`; secrets are Docker secrets (`/run/secrets/<name>`, or `<NAME>_FILE`, or `<NAME>`).

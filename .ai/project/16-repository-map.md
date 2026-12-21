# Repository Map: Crates, Apps, Tooling

<!-- tier: extended -->

> **Essence.** The crates under `crates/`, the desktop app's ten modules, and the tooling areas — read it before placing code or adding a dependency, since the layering and the network rule are decided here.

Split out of `10-project-map.md` so the compiled `AGENTS.md` stays under its size budget
(owner decision 2026-11-29, Q22). Nothing was dropped.

## Rust workspace (`crates/`)

- `homedeck-core` — domain types, configuration, paths, errors, progress, cancellation.
- `homedeck-scanner` — tree walking, ignore rules, stack detection, export planning.
- `homedeck-security` — export safety modes, secret redaction, the detector.
- `homedeck-diff` — differential export and snapshots (via `git2`).
- `homedeck-storage` — SQLite: history, snapshots, findings, migrations.
- `homedeck-tokens` — bytes and tokens, budget mode.
- `homedeck-reports` — insight reports, AI context packs, dashboard.
- `homedeck-archive` — archive building (ZIP, 7z, and RAR through RARLAB's tool),
  splitting, restore; `.7z` and `.rar` bundles are readable too.
- `homedeck-sanitize` — the sterile copy.
- `homedeck-system` — processes, ports, volumes and autostart entries over each OS's own
  interfaces, plus guarded process actions (priority, suspend/resume, close, kill, kill
  tree) that only a `VerifiedTarget` can perform. It never opens a socket.
- `homedeck-disk` — read-only disk usage: folder weight, largest files, reclaimable
  directories. No writes, no links followed.
- `homedeck-environment` — tool versions, environment variables (secrets masked) and
  `PATH`. Local only.
- `homedeck-inventory` — a read-only inventory of this computer for a reinstall or a move
  (hardware, disks, network, software, developer tools, browsers, settings, data easy to
  lose) with backups, per OS; one result folder and `report.json`. Secrets only in its
  `SECRETS/` folder, never elevates, local commands only.
- `homedeck-transcribe` — the Transcription module's work (Q68): recordings to Markdown,
  text, PDF and JSON through the CrispASR engine, ffmpeg and a browser already on the
  machine; the three-layer model catalog, the tools folder, a parallel runner with
  progress and cancellation, model comparison, the resource monitor. No network.
- `homedeck-transcribe-updates` — engine, model and catalog updates on a button: the
  second crate allowed to reach the network (I1), HTTPS to an allowlist of hosts, SHA-256
  verified, smoke-tested, with a rollback. Only the front ends depend on it.
- `homedeck-chats` — the Telegram archive (Q69) in ChatImport's format, byte for byte
  (`docs/architecture/telegram-archive-format.md`): records, parts, state, journal,
  recovery, trim, export, the `chats.toml` library, the chat selector shared by every
  front end, "dig deeper". No network.
- `homedeck-telegram` — the Telegram collector (Q69): a read-only MTProto client behind
  its own gateway trait, the session over `rusqlite`, one worker per chat of the library
  (head, catch-up, live, tail), recheck, flood waits, the disk guard, media off by default,
  and a blocking `TelegramService` facade on one thread; the import of ChatImport's settings
  and the console interrupts of a collector run from a terminal. The third crate allowed to
  reach the network (I1), never writing to Telegram (I11); only the front ends depend on it.
- `homedeck-knowledge` — search over that archive: the derived SQLite index, the query
  language, periods, discussions, duplicates, statistics, topics; the user's notes, saved
  queries and labels (`knowledge.sqlite`, never derived); knowledge packs (create, move out,
  export, import as untrusted archives, verify, mount, merge back); the tools a model may
  call. No network.
- `homedeck-ai`, `homedeck-ai-api` — stage S13: offline handoff; the API path. Stage T3 adds the
  provider-neutral chat types and the `ChatProvider` and `ToolBox` traits to the first (no
  network), and the OpenAI-compatible and Anthropic chat providers with tools and streaming
  to the second (the only place that reaches a model's server).
- `homedeck-assistant` — the assistant over the Telegram archive (Q69, T3): the agent loop,
  conversations in `conversations.sqlite`, the sent log, citation checking, the demo provider.
  Offline: a provider and a toolbox are handed in by a front end; it depends on no network
  crate and the gate keeps it that way.
- `homedeck-engine` — the eight-step pipeline and the single-file export.
- `homedeck-cli` — headless binary. `xtask` — task runner and quality gate.

## HomeDeck Server (`server/`)

The self-hosted server over the same Telegram archive (Q70): its own Cargo workspace (services
`collector`, `indexer`, `transcriber`, `analytics`, `agent`, `control-api`; the `hdctl` command
line; shared crates) and a uv workspace in `server/python` (`common`, `bot`, `enricher`,
`vision`, `linker`), over Postgres, NATS and Valkey, run by Docker Compose. Before any work there
read `server/docs/conventions.md` (its rules, including the owner's requirements Q72 and Q73,
which every task is designed and reviewed against), `server/docs/logging.md`,
`server/docs/architecture.md` and the current state in `docs/__arch__/server-handoff.md`.

## Other areas

- `apps/desktop/ui` — React 19 + TypeScript + Vite + Tailwind CSS v4 + zustand frontend
  (pnpm workspace, vitest). Ten modules under `src/modules/` (order in `registry.ts`):
  Pack, System, Disk, Environment, Autostart, Inventory (runs the inventory; its questions
  wait a minute and default to yes, and it opens the result folder), Transcription (its own
  green-and-indigo style with grain, dark and light), Telegram (search in a saved archive,
  with a demo, the collector, upkeep, packs, media and the move from ChatImport), Assistant
  (a conversation over that archive; Chat, Knowledge and Models), and the Guide
  (`F1`).
- `apps/desktop/src-tauri` — the Tauri shell (crate/binary `homedeck-desktop`), a
  workspace member calling the domain crates and `homedeck-engine` directly, beside the
  CLI rather than over it (BLUEPRINT §C.2). The webview holds **no filesystem
  permission** (`capabilities/default.json`); every file operation is a
  `#[tauri::command]`, reached only through `ui/src/api/client/` (over `api/tauri.ts`).
- `dev_tools_scripts_runner.py` (root) — a thin entry shim. `scripts/` — the Python
  dev-tools orchestrator: `runner/` and its JSON catalog, one directory per script with
  its own `config/*.json`, `_toolkit/` shared. Scripts never import each other.
- `docs/` — see the internal/external split in `10-project-map.md`. `.ai/`, `.claude/`,
  `.codex/` — assistant rules and workspaces.

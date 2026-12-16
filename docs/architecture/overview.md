# Architecture: what exists today

> What is **actually in the code**, not what is planned. Updated whenever the shape of the
> system changes: a new crate, a new layer, a new operational job. The engineering history
> is in the git log.

**Last revised:** 2026-12-16 · **Version:** 2.3.1, with the unreleased Transcription module,
the Telegram module (search over an archive, the collector with its sign-in, library, tray,
upkeep and media, knowledge packs, the move from ChatImport) and the Assistant module (chat,
knowledge, models)
(the product was named codepack until 2026-11-29; see the changelog)
**Platforms:** Windows 10/11, macOS and Linux — the quality gate runs on all three.
`cargo xtask package` produces an NSIS installer on Windows, `.deb`/`.rpm`/`.AppImage` on
Linux and a `.dmg` on macOS, each with a `SHA256SUMS.txt`. Linux packages are built on
`ubuntu-22.04`, checked for a glibc no newer than Debian 12's, and installed and run in
clean `ubuntu:24.04`, `debian:12` and `fedora:41` containers before they ship. A macOS
packaging workflow builds and inspects an unsigned `.dmg`, which is still untried on a
real Mac. Nothing is code-signed yet; the release workflow signs the Windows and macOS
files only when the signing secrets exist, and signs each checksum file with GPG when
its key and passphrase exist. The repository holds no installer binary.

## The shape of the system

```text
homedeck-core            domain types, config, paths, cancellation, time, classification
   ↑
homedeck-scanner  homedeck-security  homedeck-diff  homedeck-storage  homedeck-tokens
homedeck-reports  homedeck-archive   homedeck-sanitize
homedeck-system   homedeck-disk      homedeck-environment (→ homedeck-security)
homedeck-inventory       (→ system, disk, environment, security)
homedeck-transcribe      (→ system)
homedeck-chats           (the Telegram archive)
homedeck-knowledge       (→ chats)
homedeck-telegram        (→ chats, system; network, Q69; only the two front ends depend on it)
homedeck-assistant       (→ ai, tokens; offline: the provider and the toolbox come from a front end)
   ↑
homedeck-engine          the eight-step export pipeline, and the single-file export
   ↑                ↑
homedeck-cli      apps/desktop (Tauri + React)  ──→  system, disk, environment
   ↑        ↖      ↗
homedeck mcp   homedeck-ai, homedeck-ai-api (stage S13)
               homedeck-transcribe-updates (→ transcribe, archive; Q68)
```

Dependencies point strictly downward with no cycles. The two front ends sit **side by
side** over the engine — the desktop app calls `homedeck-engine` directly and never
shells out to the CLI. The MCP server is a third *surface*, not a third front end: it
lives inside `homedeck-cli` and calls that binary's own command builders, so an agent and
a person cannot get different answers about the same project. No `homedeck-*` crate knows
about Tauri or the frontend (invariant I8), so the core builds and tests headless.

## The crates

| Crate | What it does |
|---|---|
| `homedeck-core` | `Config` and its normalization, legacy settings migration, the six AI presets, `AppPaths`, `desktop_dir` (the default save location), `CancellationToken`, progress and log events, `safe_join`, text/binary classification, the civil-date algorithm, the `.homedeck-allow` format. |
| `homedeck-scanner` | Walks the tree, applies ignore rules (base list, per-stack, `.exportignore`, user rules), detects the stack, builds the export plan. Symlinks are never followed (I7). |
| `homedeck-security` | Safe-export modes, secret redaction (plain or with stable per-secret labels), command-line redaction for the autostart listing, and the detector: provider signatures, entropy, a keyword cascade, URL and HTTP-auth credentials, risky-code shapes. An accuracy corpus test whose thresholds may never be lowered (I9). Emits SARIF 2.1.0. |
| `homedeck-diff` | Differential export and snapshots through `git2`; never needs a `git` binary. |
| `homedeck-storage` | SQLite: seven tables plus `schema_version`, numbered migrations, history, snapshots, findings, per-project retention. `journal_mode()` makes a WAL fallback observable (`homedeck doctor`). |
| `homedeck-tokens` | Byte formatting preserved verbatim from the previous version (I4), token estimates, budget selection, and `ModelContextLimits`, which `--budget <model>` resolves through. |
| `homedeck-reports` | About thirty insight reports, `PROJECT_PROFILE.json`, `AI_CONTEXT/`, `AI_PROMPTS/`, the HTML dashboard, and the human-oriented project overview, onboarding guide and review checklist (`REVIEW_CHECKLIST.md` names a changed file as `path:line`, the first changed line, when the diff supplied one). |
| `homedeck-archive` | Archive building and restore. ZIP by default; 7z on request; RAR written by RARLAB's own `rar`/`Rar.exe` when it is installed. Splitting, set manifests, path-traversal-safe extraction bounded in size, depth and member count (I7). ZIP, 7z and RAR bundles are all read back through one validated extractor that refuses links, duplicate names and encrypted archives; RAR needs the same tool installed. |
| `homedeck-sanitize` | The sterile copy: comments stripped by tree-sitter parsers, code reformatted by a formatter found on `PATH`. Reuses the scanner's selection and the security crate's filter and redaction — never a second, less guarded path out. |
| `homedeck-engine` | The pipeline: plan → copy → structure → git → text dump → analytics → manifest → archive, cancellation checked inside each step's loops. `single_file` writes a whole project's readable source into one Markdown or text file: a plan that writes nothing, a tree, a split by token limit, a scope (all, uncommitted, since the last export), per-file overrides and a clipboard rendering. The copy step opens each planned file without following a link. The activity log (`LogSink`, `LogLine`). |
| `homedeck-system` | Running processes and occupied ports (TCP/UDP, IPv4/IPv6, state, owning PID and process), read directly from OS interfaces: `/proc` on Linux, Win32 ToolHelp and IP Helper (`windows-sys`) on Windows, libproc on macOS. Per-process CPU time, disk I/O counters and memory totals, and a `Sampler` for rates. **Process control**: lower or restore priority, suspend or resume, ask to close, kill, kill with children — only through `VerifiedTarget`, which holds a process handle (Windows) or a pidfd (Linux) for the exact PID and start time. `protection` refuses system and critical processes, homedeck's own family, other users' and unidentified ones; every action refuses when homedeck is elevated. The autostart listing, with `verify_autostart` as the one route to switching a per-user entry off or on, and disk volumes. The one crate permitted `unsafe`, confined to its FFI modules with a `SAFETY` comment on every block. It lists sockets and never opens one. |
| `homedeck-disk` | A read-only usage scan: sizes per folder, the largest files, and reclaimable directories (`node_modules`, Rust and Maven `target`, Python environments and caches, Gradle and .NET output). Redirecting links are skipped; OneDrive cloud folders are walked. Depends on `homedeck-core` only. |
| `homedeck-environment` | Developer tool versions, environment variables with secrets masked through `homedeck-security`, and `PATH` entries. Read-only. |
| `homedeck-inventory` | A read-only record of this computer before a reinstall or a move to a new one: ~80 sections (system, hardware, disks and their health, encryption, network, devices and drivers, power, accounts, programs and package lists, developer tools, browsers, language and display settings, certificates, logs, startup, scheduled tasks, user-folder sizes, data that is easy to lose), each collected by local, read-only commands per OS (PowerShell on Windows; `system_profiler`, `diskutil`, `defaults` on macOS; `hostnamectl`, `lsblk`, `ip`, `systemctl`, the package database on Linux) and recorded as `ok`, `partial`, `failed`, `timed_out`, `skipped` (needs administrator rights, never obtained by elevating) or `unavailable` (no equivalent on the OS, never faked). One result folder `homedeck-inventory_<HOST>_<UTC time>` with `README.txt`, `Summary.txt`, `Full_Report.txt`, `Combined_Report.txt`, `report.json`, `sections/`, `backup/`, `diagnostics/` and, only when asked, `SECRETS/`. Each command has a time budget and is killed on cancel; report text is redacted whatever wrote it; Wi-Fi passwords, recovery keys, product keys and credential-bearing files go only into `SECRETS/`. Runs no command that refreshes an index or checks for updates. |
| `homedeck-transcribe` | The Transcription module's work (Q68): recordings (MP3, MP4, M4A, WAV, MKV) to Markdown, text, printable HTML/PDF and JSON through the CrispASR engine, ffmpeg and a Chromium-based browser already on the machine. The tools folder and its install state; a three-layer model catalog (built in, remote, local), validated entry by entry and offered only when the installed engine lists the backend; input discovery (links not followed); output folders per recording; a runner of one to ten parallel jobs with stages, progress, an ETA, GPU-to-CPU fallback, cancellation that kills the child process, and a keep-awake guard for the run; model comparison on a fragment; a resource monitor. The engine is given explicit local paths only, never an option that downloads. No network. |
| `homedeck-transcribe-updates` | Engine, model and catalog updates on a button — the **second** crate allowed to reach the network (I1, Q68). HTTPS to an allowlist of hosts checked on every redirect; resumable downloads verified by SHA-256; a new engine smoke-tested before it is switched to; the previous engine and model kept for a rollback. Only the front ends depend on it. |
| `homedeck-chats` | The archive of Telegram chats (Q69), in the format of ChatImport byte for byte: records as JSON lines in monthly parts, `state.json`, the journal that makes a rewrite of a month crash-safe, recovery, trimming, the integrity check, the JSON export, the `chats.toml` library, chat references, one writer at a time through an operating-system lock. `selector` names a chat from a `--chat` (id, `@username`, link, folder, title or library name) for every front end and for the search's `chat:` filter; `ChatState::reopen_below_floor` and `lower_floor` are "dig deeper" (from the floor, so a trimmed range is fetched again); `reader::find_message` reads one message by id. A line that was read is never serialised again, so unknown fields and kinds survive. The format is described in [telegram-archive-format.md](telegram-archive-format.md) and held by golden files recorded from ChatImport. No network. |
| `homedeck-knowledge` | Search over that archive (Q69). An SQLite index with FTS5 trigrams, so a hit is a substring in any language whatever the case, accents or "е/ё"; derived, one writer, deleted and rebuilt on any mismatch, in the data directory and never in the archive. An incremental pass compares each part with its mark (bytes read, checksums of both ends) and reads only what is new; a rewritten part makes the whole chat re-read without a gap in the results. One query language (words, phrases, exclusions, `OR`, brackets, filters) compiled to bound parameters, and periods such as "last week" in Russian, English and Spanish resolved to exact bounds in the user's time zone. Sender names never enter the index. T4 adds discussions (`thread_id` from replies, forum topics and one sender's run within three minutes; incremental on append, recomputed for late history), duplicate fingerprints (`dup_key`, FNV-1a over the search key with digits and links neutralised; "hide duplicates"), statistics (by day, week, chat, topic or discussion), topics from `topics.toml` (edited keeping comments; `topic_hits` recomputed when the file's hash changes), `userdata/` (`knowledge.sqlite`: notes with sources and validity, saved queries, labels; forward-only migrations; the user's data, never deleted on its own), and `packs/` (`pack.toml` + `checksums.sha256` in `<archive>/_packs/<id>`: create, move out under the archive lock with the floor raised to `packed`, export and import through `homedeck-archive` with a ZIP link scan, strict paths and every checksum checked first, verify, a registry of mounted packs, merge back). `SearchSources` searches the live index and the mounted packs' indexes as one; `packs::toolbox_over_everything` gives every front end the toolbox over all of it. The tools a model may call: `list_sources`, `resolve_period`, `search_messages`, `get_context`, `get_thread`, `message_stats`, `search_notes`, `save_note_draft` (which saves nothing). No network. |
| `homedeck-assistant` | The assistant over the Telegram archive (Q69, T3): the agent loop (rounds, calls per round, a token budget, a time limit, cancellation between and inside requests), conversations in `conversations.sqlite` (turns, per-conversation sender aliases, citations), the **sent log** (every request body, without the key, one file per request, kept for a time and a size), history compaction, the check of every `[c:chat:message]` marker against what the tools returned in that conversation, a no-tools mode for models that cannot call tools, the demo provider (no key, no network), and `assistant.json`, whose settings build the tools' context in one place (`AssistantSettings::tool_context`) for the assistant and for `homedeck mcp`. It depends on no network crate: a `ChatProvider` and a `ToolBox` are handed in. |
| `homedeck-telegram` | The collector's engine (Q69): the **third** crate allowed to reach the network (I1), over MTProto through a pinned `grammers-client`, and only ever a reader of Telegram (I11, an allowlist test over its sources). A `TelegramGateway` trait hides the library; a scripted gateway stands in for it in every test, and the real one has not met Telegram yet (the owner's live check, Q69). `credential` keeps `api_hash` in the OS credential store and nowhere else. One thread runs a worker per chat: newest month, catch-up, live events, old history; a daily recheck finds edits and deletions, and a message is written down as deleted only after Telegram was asked for it by id. FloodWait and pacing, a disk guard, media off by default, a supervisor that survives a panic of the library. The session is a file of its own, owner-only where the system has such permissions, never inside the archive. `TelegramService` is a blocking facade with a channel of events; its status carries each library entry's last lookup (never an invite hash) and each chat's last recheck. `import` reads ChatImport's `config.toml`, `chats.toml` and archive folder into a plan that is shown before it is applied (`api_hash` to the credential store, its session never read); `interrupt` turns Ctrl-C, Ctrl-Break and closing the console into a graceful stop for a collector run from a terminal; `paths` names the library and the session for every front end. |
| `homedeck-ai` | Stage S13's offline half: a briefing file and a command for a coding agent already on the machine. No transport. Stage T3 adds the provider-neutral chat types (`Block`, `ChatRequest`, `ChatResponse`), the blocking `ChatProvider` and `ToolBox` traits, and provider profiles with their presets as plain data; still no network. |
| `homedeck-ai-api` | Stage S13's API path: `ask`, the OS credential store, the Anthropic client behind the `AiProvider` trait, TLS through `rustls` with roots from the OS store. One of the three crates allowed to reach the network (I1). Stage T3 adds `chat/`: an OpenAI-compatible provider (NVIDIA, OpenRouter, OpenCode Zen, Groq, OpenAI, Ollama, LM Studio) and an Anthropic one, both with tools and streaming, over one transport (https only, http for this computer; no redirects; timeouts of 15 s to connect and 120 s to the first byte; two retries before the first byte, one wait for `Retry-After`; the stream is read line by line so a cancellation closes the connection), a Server-Sent Events parser, and one credential entry per profile (`ai-profile:<id>`). |
| `xtask` | Task runner and quality gate. |

## The front ends

**`homedeck-cli`** — the `homedeck` binary: `export`, `preview`, `scan`, `verify`,
`explain`, `onefile` (`--tree`, `--split-tokens`, `--changed`, `--include`, `--exclude`, `--dry-run`), `sanitize`, `handoff`, `ask`, `key set|status|clear`, `init --hook`,
`settings export|import`, `history` (`--compare BASE TARGET`), `inventory` (`--out`, `--no-secrets`, `--yes`, `--sections`; two questions that wait 60 s and default to yes, progress on stderr, no file manager opened), `transcribe run|status|updates|rollback` (`updates` is the only subcommand that reaches the network; `--apply` installs), `knowledge search|context|reindex` (the Telegram archive), `assistant ask|profiles` (a question about it; the `demo` profile needs no key and no network, any other needs the AI switch on and, for a cloud one, `key --profile <id> set`), `knowledge notes|packs` (the user's notes and knowledge packs; destructive ones preview until `--yes`), `telegram status|login|logout|dialogs|library|run|recheck|trim|backfill|check|export-json|import-chatimport` (the collector in a console with a graceful Ctrl-C, and the archive's upkeep under its lock without connecting; exit code 4 while the window holds the archive), `doctor`, `completions`, and `mcp`. Published
contracts, each in its own module with its own tests:

- **Exit codes** `0` success, `1` error, `2` bad arguments, `3` critical secrets found, `4`
  the Telegram archive is held by another homedeck process. A real failure always outranks
  "secrets found".
- **`--json`** carries `schema_version` and a `command` discriminator with a flattened
  payload. Machine output is the only thing on stdout; progress and errors go to stderr.
- **Configuration** resolves defaults → global settings → `.homedeck.toml` (the old
  `.codepack.toml` and `.codepack-allow` are still read) → flags, the
  narrower scope winning; a preset applies just before the flags. An unknown key in
  `.homedeck.toml` is an error.

`scan` forces safe mode to `full` (it answers "are there secrets in this project", not "is
my bundle clean"), reads the working tree, the index (`--staged`) or the history
(`--history`), writes SARIF (`--sarif`) and gates on `--fail-on <severity>` (default
`critical`). An export or single-file output inside the project is refused (I2); with no
`--out`, `onefile` writes to the user's Desktop and `export` to the project's parent
folder.

**`homedeck mcp`** — the Model Context Protocol over stdin/stdout (JSON-RPC 2.0, one
message per line) with four project tools — `homedeck_preview`, `homedeck_scan`,
`homedeck_explain`, `homedeck_export` — and the Telegram archive's read-only tools
(`mcp/telegram.rs`): `telegram_list_sources`, `telegram_resolve_period`, `telegram_search`,
`telegram_context`, `telegram_thread`, `telegram_stats` and `knowledge_search_notes`, the
assistant's own toolbox under MCP names, opened once per session over the live archive, the
mounted packs and the notes, with pseudonyms stable for the session; `save_note_draft` is never
offered. stdio only; a failed tool answers with `isError` inside a successful
result so the model can read the reason.

**`apps/desktop`** — the Tauri shell (`homedeck-desktop`) and a React 19 + TypeScript +
Vite + Tailwind CSS v4 frontend with zustand state and a vitest suite that `cargo xtask
gate` runs. The app is a set of **modules** chosen from a switcher in the top bar; each
module is a horizontal workspace of cards:

- **Module 1 "Pack"** — the export product: project, settings (also per project), security,
  preview tree with manual overrides, the single-file export (split, tree, scope, plan,
  copy to clipboard — always redacted), progress log, result (handoff, ask, bundle
  reports), history with a comparison of two runs, analytics, sterile copy.
  Every file the app saves for the user (bundle, single file, sterile copy, exported
  settings) is shown in the OS file manager afterwards unless `open_folder_after_save` is
  turned off (Pack settings; default on). New saving features call
  `commands::reveal::after_save(&path, &config)` from the writing thread: it is a no-op
  when the setting is off and only logs when the file manager cannot be reached. The CLI
  never opens one.
- **Module 2 "System"** — processes and ports from `homedeck-system`, with CPU and disk
  columns, sparklines, "What is slowing my PC?", and an action menu where every action is
  confirmed, with an undo strip. Processes the app suspends are kept in a journal
  (`suspended.json` in the data folder) that is rewritten after every change; they are
  resumed on tray Quit and normal exit (a window close only hides it while a tray exists), on `SIGTERM`, `SIGINT` and `SIGHUP`
  on Unix (`signals.rs`), and at the next start after a crash.
- **Modules 3–5 "Disk", "Environment", "Autostart"** — read-only views over
  `homedeck-disk` and `homedeck-environment`, and the autostart listing, whose entries of
  the current user can be switched off and on (nothing is deleted; `verify_autostart`
  re-reads the entry, matches its fingerprint and refuses when homedeck is elevated —
  Windows through `StartupApproved`, Linux through a `Hidden=true` override in the user's
  `autostart` directory, macOS through `launchctl disable`/`enable`). The modules other
  than Pack load their slides on first use.
- **Module 6 "Inventory"** — the screen over `homedeck-inventory`, before the Guide: Start
  (destination, section groups, a notice when not elevated), Questions, Progress and
  Result. The plan's questions are asked one at a time; each waits its own timeout (one
  minute) in `store/inventory.ts` and then takes its default answer, which is yes; a no
  to the administrator question ends the flow before anything runs. A run that finishes
  without being cancelled opens its folder through `commands::reveal::after_save`
  (decided by `folder_to_reveal`). Section titles are localized in the UI by section id.
- **Module 7 "Transcription"** — the screen over `homedeck-transcribe` and
  `homedeck-transcribe-updates`: Files (pick or drop files and folders, language, model,
  speakers, formats, one to ten parallel jobs with a memory forecast, destination), Console
  (per-recording stages and progress, the whole run's share done and time left, a live log,
  and the machine's load from `transcribe:resources`), Result, and Components (tools folder,
  engine builds, models, check and apply updates, roll back, add a model by hand, compare
  models per language). It keeps its own green-and-indigo palette with a grain texture, a
  dark and a light variant (`:root[data-module="transcribe"]`, `[data-theme="light"]`).
  Recognition offers the speech-detection level and the audio clean-up, which reach the
  engine (`engine::command`) and ffmpeg (`media::extract_spec`) for runs and comparisons. The module does one thing at a time
  (`TranscribeActivity`): a run, a comparison or an update. A run that ends with something
  transcribed opens its folder through `commands::reveal::after_save`.
- **Module 8 "Telegram"** — the screen over `homedeck-chats` and `homedeck-knowledge`: Overview
  (chats, records, dates), Search (debounced, filters, highlighted matches, neighbours of a
  message, **Open in Telegram** for `t.me` message links only), Data (statistics, read-only
  check, upkeep: a trim shown before it runs, dig deeper, recheck and repair, through the
  running collector or else under the archive lock; knowledge packs; JSON export; index
  rebuild), Library (`chats.toml`, edited by position so an invitation hash never reaches the
  webview; a chat picked from the account's dialogs; each entry's last lookup) and Settings
  (the archive folder, the account's keys, media downloads, the move from ChatImport with a
  preview). The Overview carries the collector: the sign-in wizard, start and stop, pause per
  chat, disk and flood waits. `TelegramHost` owns the one running `TelegramService`, forwards
  its events as `telegram:status`, `telegram:login` and `telegram:log`, starts it at launch
  when collection is on, and stops it in `shutdown::release`; the tray offers pause and
  resume and names the state. `KnowledgeHost` keeps
  the index current on one thread and reports through `knowledge:index`. A demo archive of
  invented messages lives in the data directory. Message text is only ever plain text.
- **The last module, "Guide"** — the product explained in plain words, in English and
  Russian (`i18n/guide/`). Every explanation elsewhere sits behind a help hint (a
  question-mark icon: tooltip on hover or focus, dialog on click, a link to the matching
  Guide section); the hint topics are in `i18n/help/topics.ts`.

- **Module 9 "Assistant"** — a conversation with a model over the archive, in three slides. Knowledge: notes with search and an editor, saved searches that open in the Telegram search, topics with their counts, and which packs the assistant sees; **Save to knowledge** under an answer opens a draft that is saved only on Save. A pseudonym in an answer is shown with the sender's name from the archive, `u3 (Ana)`, on this screen only. Chat: a list of conversations, streamed answers, "How I searched" (every tool call and what it found), citation chips that are buttons only for a message a search of that conversation returned (anything else is text with a warning), buttons for a period when the assistant asks for one, a period fixed above the box that the model cannot change, a one-time notice before the first question to a cloud profile, and "What was sent" (the sent log). Models: profiles for the demo, Ollama and LM Studio, NVIDIA, OpenRouter, OpenCode Zen, Groq, OpenAI and Anthropic, with the key kept in the credential store and never shown, the privacy, period and limit settings, and the switch `ai_api_enabled`. An answer is drawn from a parsed tree (paragraphs, lists, emphasis, code, citation chips): no HTML is inserted and an address is never a link. `commands/assistant/` runs one answer at a time on its own thread and reports through `assistant:event` and `assistant:finished`.

`Alt`+`1`…`9` switch modules in the order of the top bar; the Guide stays last.

**The tray** (`tray.rs`) holds "Show homedeck" and "Quit", with labels in the interface
language chosen at startup. Closing the window hides it only while the tray icon exists
(`close_action`); with no icon the close exits. Quit goes through `tray::quit`, which
resumes what the app suspended before exiting. Paths reaching the interface have Windows'
verbatim `\\?\` prefix removed. The one logo is the dark variant
(`assets/brand/homedeck-dark.png` and the generated icons).

Dark and light monochrome themes, the palette shifting slightly per module. The window
fits the monitor it opens on and derives an interface scale from the work area until the
user picks one (`Ctrl +`/`-`/`0`, `Ctrl`+wheel, status bar). The default save folder is
the Desktop from the OS known-folder lookup, falling back to `desktop_dir`. The webview
holds **no filesystem permission** (`capabilities/default.json`): every file operation is a
`#[tauri::command]` reached through one typed client module, and the content security
policy admits no remote source. Exports run on a background thread with a run id and can
be cancelled. S13's ask card refuses a bundle with critical findings unless overridden;
the API key crosses the IPC boundary inbound only.

## Supporting parts

| Part | State |
|---|---|
| Quality gate (`cargo xtask gate`) | Format, clippy with warnings denied, tests, `cargo deny`, ignored-advisory review, frontend format/typecheck/lint/tests, the `scripts/` suite, agent-rule sync, report redaction, network isolation, installer artifact. Runs every section and reports all of them; writes `target/gate-logs/<timestamp>/` (summary, per-command logs, JUnit XML) and a `latest/` copy, keeping 20 runs. |
| Network isolation | A gate step enforcing I1: only `homedeck-ai-api`, `homedeck-transcribe-updates` and `homedeck-telegram` may declare a network client (`grammers-*` and `tokio` count), only `homedeck-cli` and `homedeck-desktop` may depend on them, and `libsql` must stay out of `Cargo.lock`. |
| Report redaction | A gate step: raw file content is reachable only through `text::read_text_unredacted`, and every caller is declared with a reason in `crates/xtask/src/report_redaction.rs`. |
| Golden parity (`tests/golden/`) | References produced by running the previous implementation on three fixtures; regenerated by `cargo xtask golden`, never edited to pass. |
| Machine paths in artifacts | `Config::disclose_absolute_paths`, off by default: artifacts carry the project's name instead of absolute paths. |
| Activity log | A daily-rotating, redacted log (`LogLine` can only be built through the redactor) plus a separate `homedeck-panics.log`; `homedeck doctor --collect-logs DIR` copies it out with the home directory replaced by `<home>`. |
| Extracted-bundle cache (desktop) | Under `AppPaths::data_dir()`, swept at startup by age (14 days) and total size (1024 MB). |
| Packaging | `cargo xtask package`. Windows: NSIS, per-user install without elevation, a consent page the computer's owner must accept before installing, version metadata; the identifier is `dev.homedeck.desktop`, so it installs beside an old codepack. macOS: a `.dmg`. Linux: `.deb`/`.rpm` (also carrying `/usr/bin/homedeck`, its man page and bash/zsh/fish completions, the CLI cross-built in `debian:12`) and `.AppImage`. No executable packers; checksums beside every bundle. The Windows installer replaces an older homedeck in place (one product name) and, from a pre-install hook (`installer/hooks.nsh`), silently runs the uninstaller of an earlier per-user codepack installation, which removes its program and shortcuts and leaves its data to the first-start migration; a missing entry or uninstaller is skipped. The one brand icon is the dark variant under `assets/brand/`. |
| Releases | `release.yml` publishes a GitHub Release on a `v*` tag (Windows, Linux and a macOS `.dmg` leg) and attests every file with `actions/attest-build-provenance`; signing steps run only when their secrets exist, and a release then carries `SHA256SUMS-<format>.txt` with a detached `.asc` for each. No auto-update, by decision. |
| End-to-end tests | `apps/desktop/e2e`: a smoke suite that starts the real release binary and drives its window through `tauri-driver`. Outside the gate: locally on Windows through the `e2e-real-window` dev script, on Linux through `e2e-linux.yml` (written, not yet run on GitHub). No project can be opened from a test, so the export flow is not covered. |
| CI | `ci.yml`: the gate on `ubuntu-latest`, `macos-latest` and `windows-latest` independently, with annotations naming each failing section and test; every action pinned by commit SHA, `persist-credentials: false`, `contents: read`. `package-linux.yml` (path-filtered, on `ubuntu-22.04`) builds the Linux packages, gates the desktop binary's glibc requirement against Debian 12 and installs the packages in clean containers; `package-macos.yml` (path-filtered) builds the `.dmg` unsigned and inspects it. `perf-smoke-weekly.yml` runs the ignored 5k-vs-50k-file scaling test with a per-step breakdown, a 300 MiB scan test and the archive mid-file cancellation test. |
| Project config (`.homedeck.toml`) | TOML at the project root, all fields optional, overriding global settings. A legacy `.codepack.toml` is still read. |
| GitHub Action (`action.yml`) | A composite action running `scan` and emitting SARIF; builds from source. |
| Dev scripts (`dev_tools_scripts_runner.py`, `scripts/`) | The cross-platform door to routine jobs: quality gate, formatting, dev run, installer, doctor, hooks, clean, selftest, the real-window end-to-end run. |

## Known debt

- **Transcription has run for real on Windows only.** Its Linux and macOS paths (engine
  builds from `.tar.gz`, `systemd-inhibit` and `caffeinate`, `/proc/stat` and mach CPU
  readings, the browser lookups) are compiled, linted and unit-tested, never executed. GPU
  load is read on Windows only.
- **An engine update from a `.tar.gz` was never installed end to end**: no live tarball was
  used; extraction is tested on built archives and the install path through a zip.
- **Hugging Face drops connections now and then**; the updater retries and resumes, and an
  item that still fails is reported as unchecked rather than failing the whole check. A
  download has no idle timeout (a stalled one ends on cancel or after six hours).
- **The remote catalog layer answers 404 until this repository's `main` carries
  `crates/homedeck-transcribe/catalog/models.json`.**
- **An installed model file is re-hashed only when its size changes**; a replacement of the
  same size keeps the recorded hash until then.
- **The PDF needs a Chromium-based browser** (Edge, Chrome or Chromium); without one the
  other documents are written and the job carries a warning.

- **No complete exchange with a provider has been made.** S13's API path is tested end to
  end and a real TLS handshake with the endpoint is proven, but a question-and-answer
  round trip needs a real key, which no session building it had.
- **A send cannot be cancelled** — `ureq` has no handle to interrupt a request in flight.
- **The MCP server** handles one request at a time (cancellation is honoured: a cancelled
  tool answers with what it finished).
- **RAR needs RARLAB's tool installed**; without it RAR output is refused with install
  instructions.
- Artifact localization is a pilot (one report and the text-dump header); the rest is English.
- Redaction labels reach the text dump and git reports, not scan artifacts (an I5 change).
- A history scan stops at 500 commits and 8 MB per file version unless told otherwise;
  both limits are reported.
- Archive splitting uses First-Fit, not First-Fit Decreasing.
- A short word-like password is indistinguishable by shape from a host name outside a URL.
- `homedeck-reports` checks cancellation between reports, not inside each report.
- Cancelling inside one large file interrupts the sterile copy's packer and the export's
  ZIP and 7z writers.
- The copy step opens a file without following a link (`O_NOFOLLOW`, or a reparse-point open
  checked on the handle), so there is no longer a window in which a swapped-in link is
  read. **A swapped parent directory is still not covered**: both flags apply to the last
  path component only.
- The desktop opens a fresh SQLite connection per history command rather than sharing one;
  there is no two-process WAL contention test.
- The copy step is sequential; whether parallelizing it pays off awaits the weekly
  performance numbers.
- Process control: a failed suspend whose rollback also fails is not journalled, so exit
  does not retry it; `Lower priority` on a
  process that is already low is recorded as lowered, and undoing it raises it to normal.
- Restoring a priority is normally refused on Linux and macOS, and a Windows resume
  removes one suspension from every thread, including one homedeck did not add.
- Nothing new has run on macOS (it type-checks); Linux ran `homedeck-system` in a
  container. The Disk module refuses a link as its root; a `.7z` made by 7-Zip itself is
  read, a folder entry inside a solid block may be refused.
- Paths containing non-UTF-8 bytes or a literal backslash are excluded with a reason on
  Linux/macOS rather than exported.

## What came before

Project Exporter Desktop 1.0.1: Python 3.11+, PySide6, about 13,400 lines, Windows only,
PyInstaller and Inno Setup. It remains the behavioural reference for constants and artifact formats, and its
recorded output is what `tests/golden/` compares against. It was rewritten for cross-platform reach,
performance without the GIL, static typing, SQLite storage, and a stronger secret detector.

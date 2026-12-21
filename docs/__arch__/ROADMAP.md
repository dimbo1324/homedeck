# ROADMAP — homedeck on Rust + Tauri

> **Purpose.** The plan: **what** is built, **in what order**, and **what is done**. The
> product specification is [BLUEPRINT.md](BLUEPRINT.md); owner decisions are
> [open-questions.md](open-questions.md); agent rules are `AGENTS.md` / `CLAUDE.md`.
>
> **This file is the source of truth for progress.** An agent in a new session locates
> the project's current point here.
>
> Translated to English and condensed on 2026-11-28 (owner decision, Q52). The
> day-by-day narrative that used to live here is in the git history and in each
> question's entry in `open-questions.md`; this file keeps what a future engineer needs.

- **Project:** homedeck (renamed from codepack on 2026-11-29; before that Project Exporter Desktop 1.0.1, Python/PySide6, Windows only)
- **Stack:** Rust core · Tauri desktop · TypeScript UI (React since 2026-11) · SQLite
- **Platforms:** Windows 10/11, macOS, Linux (owner decision 2026-09-06, reversing the
  2026-07-26 narrowing). The gate runs on all three CI legs. Packages: NSIS on Windows,
  `.deb`/`.rpm`/`.AppImage` on Linux, `.dmg` on macOS (unsigned).
- **Legacy reference:** the legacy archive in git history (§5; `.ai/project/14-legacy-reference.md`)
- **Development mode:** about 90% of tasks are done by AI agents

---

## 0. How to use this file

### Status convention

A stage may carry a status line under its heading:

```text
**Status.** <what shipped: crates, modules, commands, tests> — <date>
```

- A stage **with** a `**Status.**` line is done (possibly partially, with an honest list
  of what is not included).
- **The first stage without one is next.**

### Order is binding

Stages run `S0 → S1 → … → S14`. Starting a later stage before its dependencies requires
an **explicit owner decision** recorded in `open-questions.md`.

### What "done" means

Every acceptance item met, the quality gate green, state documents updated
(`docs/architecture/overview.md`), and the `**Status.**` line added here.

---

## 1. Stage table

| # | Stage | Tranche | Depends on | Status |
|---|---|---|---|---|
| S0 | Repository foundation and quality gate | Core | — | done |
| S1 | Domain types and configuration (`homedeck-core`) | Core | S0 | done |
| S2 | Scanner: walk, ignore, stack detection (`homedeck-scanner`) | Core | S1 | done |
| S3 | **Security** (`homedeck-security`) | Core | S1 | done |
| S4 | Diff and snapshots (`homedeck-diff`) | Core | S1 | done |
| S5 | SQLite storage (`homedeck-storage`) | Core | S1 | done |
| S6 | Bytes, tokens, budget (`homedeck-tokens`) | Core | S1 | done |
| S7 | Reports and analytics (`homedeck-reports`) | Core | S2, S3, S4, S6 | done |
| S8 | Archiving (`homedeck-archive`) | Core | S1 | done |
| S9 | Pipeline orchestrator (`homedeck-engine`) | Core | S2–S8 | done |
| S10 | CLI / headless | Interface | S9 | done |
| S11 | Tauri shell and UI | Interface | S9 | done (frontend rewritten in React with a module system, 2026-11-28) |
| S12 | Human-oriented results | Value | S7, S11 | done — Q20 `path:line` anchors shipped 2026-11-29; Q19 closed as won't do |
| S13 | Direct AI integration | Value | S10 or S11 | done — both forms reachable from both front ends; no complete live exchange with a provider yet (needs the owner's key) |
| S14 | Packaging, signing, distribution | Release | S11 | **partial** — NSIS (per-user, consent page), `.deb`/`.rpm`/`.AppImage`, `SHA256SUMS.txt`, CLI + man page + completions in `.deb`/`.rpm`, GitHub Releases with SLSA provenance on `v*` tags, macOS `.dmg` (2026-11-29), secret-gated Windows/macOS signing and GPG-signed checksums; not done: a certificate or signing key (owner), notarisation; no auto-update by decision (Q1) |

Outside this table by owner decisions: Inventory, Transcription (§15), Telegram and Assistant
(§16, T0–T7), and **HomeDeck Server (§17, SV0–SV6, from 2026-12-20)**.

**Tranches.** *Core* — a working engine without an interface. *Interface* — ways to use
it. *Value* — capabilities beyond parity. *Release* — delivery to users.

> **Parity rule.** The Core tranche must reproduce the legacy behaviour (§5). New
> features may be added within a stage **only** after parity is reached in that stage.

---

## 2. Core tranche

### S0 — Repository foundation and quality gate

**Goal.** An empty but production-ready repository: builds, checks, runs in CI on three OSes.

**Scope.** Cargo workspace (`crates/`), pinned `rust-toolchain.toml`, `cargo xtask` as the
single check runner (`gate`, `fmt`, `lint`, `test`, `sync-agents`, `doctor`), gate =
`fmt --check` + `clippy -D warnings` + `test` + `deny`, GitHub Actions matrix on three
OSes, `.gitignore`/`.editorconfig`, `AGENTS.md` sync moved from a temporary Python script
to `cargo xtask sync-agents`.

**Acceptance.** `cargo xtask gate` green locally and in CI on all three OSes;
`sync-agents --check` part of the gate.

**Status.** Workspace (toolchain 1.97.1, `rustfmt.toml`, central workspace lints) with ten
placeholder crates; `cargo xtask` with all six commands replacing the Python script; CI
matrix confirmed green on all three OSes (run #36, `d76d702`). Two rule modules marked
`tier: extended` to bring `AGENTS.md` back under 30 KiB — 2026-07-22.

---

### S1 — Domain types and configuration (`homedeck-core`)

**Goal.** A shared vocabulary for every other crate.

**Scope.** Pipeline types (`ExportPaths`, `CopyStats`, `TextDumpStats`,
`RiskPreviewReport`, `ArchiveBuildResult`); `Config` with **all 26 legacy fields**
(BLUEPRINT §A.3), normalization and defaults; legacy settings migration; progress/log
channel and `CancellationToken`; cross-platform paths (§D.4); `thiserror` errors.

**Acceptance.** Normalization unit tests with safe-default fallback; config round-trip;
legacy JSON import checked on a real legacy file.

**Status.** `Config` (26 legacy fields + `schema_version`), `normalized_*`/`effective_*`
methods, migration of `~/.project_exporter_desktop.json`, five AI presets (data only),
`AppPaths`, `CancellationToken`, `ProgressEvent`/`LogEvent` over `crossbeam-channel`,
`CoreError`. 56 tests; `cargo deny check` in the gate from here on (run #38, `67f2513`).
Paths are resolved by hand from environment variables instead of `directories` (MPL-2.0
dependency avoided, decision 2026-07-22). Not included then: the legacy profiles file
(later Q8) and `.codepack.toml` (later Q6) — 2026-07-22.

---

### S2 — Scanner: walk, ignore, stack detection (`homedeck-scanner`)

**Goal.** Decide **which files take part** in an export.

**Scope.** Tree walk without following symlinks; the 18-name `IGNORED_DIR_NAMES` base
list; `.exportignore` (gitignore-like: `dir/`, `!` negation, globs, always-include);
12-stack detector with merged extra exclusions; text/binary classification; export plan
(`28_export_plan.json/.md`).

**Acceptance.** Golden tests against legacy plans on per-stack fixtures; property tests
for ignore rules.

**Status.** `build_export_plan()` with base ignores, stack directories and
`.exportignore`/custom rules (safety modes and diff selection are S3/S4). Constant sets
verified byte-for-byte against the archive: `TEXT_EXTENSIONS`/`BINARY_EXTENSIONS` hold
**133/84** entries (not the planned 135/89). Walk on `walkdir` (not `ignore`, whose
gitignore semantics differ from legacy), hand-written `fnmatch.translate` equivalent,
cancellation inside the walk loop, `rayon` for candidate stat. 98 tests (run #40,
`5d215ab`). Deliberate deviations: `*.egg-info` really matches as a glob (legacy's was
dead code); `generated_at` is UTC. Later additions: five systems stacks (Linux kernel,
C/CMake, C/Meson, C/Autotools, C/Make, 2026-07-26) and root-relative ignore entries (Q23)
— 2026-07-23.

---

### S3 — Security (`homedeck-security`) — the product's core value

**Goal.** Keep secrets from leaking.

**Scope — parity first.** `safe`/`balanced`/`full` with the exact suffix/name sets
(§A.4.1); the `.env` vs `.env.example`/`.env.sample` rule; `<REDACTED>` content
redaction; heuristic scanner v3 (sensitive files, four confidence levels, nine risky-code
rules, self-protection); `.txt`, `.json`, **SARIF 2.1.0** outputs.

**Scope — then new (§B.1).** Provider signatures (AWS, GitHub, Google, Slack, Stripe,
OpenAI, Anthropic, Telegram, JWT, PEM); Shannon entropy (4.0 bits/char at ≥20 for base64,
3.0 at ≥32 for hex, plus context); an `aho-corasick` prefilter. **No network validation.**

**Acceptance.** Fixture findings match legacy; precision/recall/F1 corpus tests (recall up,
precision not down); SARIF valid against 2.1.0.

**Status.** Full stage: `policy/`, `redact.rs` (the legacy back-reference regex rewritten
without back-references, proven equivalent by test), keyword cascade + nine risky-code
rules verbatim, ten provider signatures (Anthropic `sk-ant-` takes precedence over OpenAI
`sk-`), entropy, prefilter, `scan/` with `.txt`/`.json`/`.sarif` writers 1:1 with legacy
(SARIF `level` is never `"note"` — a reproduced legacy quirk). Cancellation checked per
file. **Corpus baseline (invariant I9):** parity mode P=1.000 R=0.312 F1=0.476; full mode
P=1.000 R=1.000 F1=1.000. Review found and fixed an I3 leak (overlapping spans dropped
instead of merged). 118 tests (run #42, `03dba9b`). UTF-8 only with lossy fallback (the
six-encoding chain belongs to S9's text dump). "AWS secret by context" was added later
(Q15) — 2026-07-23.

---

### S4 — Diff and snapshots (`homedeck-diff`)

**Goal.** Export only what changed.

**Scope.** Four modes (`all`, `last_export`, `git_ref`, `uncommitted`); git through
**`git2`**, never a subprocess; streaming SHA-256 snapshots (1 MB chunks) with `size`,
`loc`, `mtime_ns`; renames, deletions, spaces and Unicode in paths;
`29_export_comparison_report.md`.

**Acceptance.** All four modes tested on temporary repositories; a cancelled or failed run
never overwrites the baseline.

**Status.** `snapshot/` (hashing with `sha2` over raw bytes, symlink-safe walk with
caller-supplied exclusions and text predicate, cancellation yields `Err(Cancelled)`,
never a partial snapshot), `selection/` (non-repo or git error falls back to `all` with a
warning), the comparison report (sections and 500-entry truncation as legacy).
`git2` with `vendored-libgit2` and no `https`/`ssh` features — the first C library in the
graph, no network code (I1). 40 tests (run #44, `0fcb648`). Legacy `incremental.py` is
dead code and was not ported; `diff_target_ref` was dead in legacy (later made real, Q9).
The full I6 guarantee belongs to S9 — 2026-07-23.

---

### S5 — SQLite storage (`homedeck-storage`)

**Goal.** Replace flat JSON with a real database (BLUEPRINT §D).

**Scope.** Seven tables + `schema_version`; `foreign_keys=ON`, WAL, batched snapshot
inserts; §D.3 indexes; numbered migrations; **legacy history import**; per-project retention.

**Acceptance.** Migrations tested on empty and populated databases; legacy import
checked; two concurrent sessions do not corrupt data.

**Status.** Schema with every index and `ON DELETE CASCADE`, pragmas applied on every
connection, embedded numbered migrations with an idempotent runner, `rusqlite` `bundled`.
`record_export_run` writes in one transaction; **there is no `UPDATE` of
`snapshot`/`snapshot_file` anywhere**, which structurally guarantees I6.
`project.last_export_at` advances only for a successful run. Legacy import is opt-in;
broken individual records are skipped with a warning, an unreadable file is an error.
The crate depends on no other `homedeck-*` crate. 22 tests including real-file WAL
concurrency (run #46, `f01721e`). Later fixes: two first-open races (IMMEDIATE migration
transaction; WAL switch retried because it bypasses the busy handler), 2026-09-06 —
2026-07-24.

---

### S6 — Bytes, tokens, budget (`homedeck-tokens`)

**Goal.** Accurate size, in bytes and in tokens.

> **Owner requirement:** bytes stay wherever they were; tokens are an addition.

**Scope.** `format_bytes` 1:1; the `B/3.5` fallback; a calibrated model (§E.1); per-file
estimates; `MODEL_CONTEXT_LIMITS` in an updatable JSON; **fit to budget** (§E.5).

**Acceptance.** Byte values match legacy (regression test); budget selection is
deterministic and explainable.

**Status.** `format_bytes` exact port (B/KB/MB/GB/TB, `.2f`); `estimate_tokens_fallback`
is the **real** legacy formula `max(1, round(B/3.5))` (the archive wins over BLUEPRINT's
ceiling); `estimate_tokens_refined` beside it (I4); `ModelContextLimits` with the four
legacy entries; `fit_to_budget` greedy by importance/tokens with a deterministic
tie-break and an explicit exclusion reason. No `tiktoken-rs`. No dependency on any other
`homedeck-*` crate. 18 tests (run #48, `cab79df`). Done in one task with S7 by owner
instruction — 2026-07-24.

---

### S7 — Reports and analytics (`homedeck-reports`)

**Goal.** Reproduce the ~30 insight reports and the AI packs.

**Scope.** Every §A.7 report, `PROJECT_PROFILE.json`, `INDEX.md`, `manifest.json`,
`AI_CONTEXT/`, `AI_PROMPTS/`, `CUSTOM_PROMPT.md`, `REPORT_DASHBOARD.html`,
`14_dependency_graph.mmd`, the five profiles and report gating, per-report failure
isolation (`ERROR_<name>.txt`); new: artifact localization (§B.6) and the plugin catalogue.

**Acceptance.** Every report generated; structural golden comparison; a forced-failure test.

**Status.** Reports 01–26, `PROJECT_PROFILE.json`, `REPORT_PLUGINS.json`, `AI_CONTEXT/`
(11 files), `AI_PROMPTS/CUSTOM_PROMPT.md` (legacy really produces only this one),
the dashboard (tolerant of the not-yet-existing `27_archive_plan.md`), `manifest.json`
and `INDEX.md` writers. `28_`/`29_` come from S2/S4; `27_` from S8. Git reports via
`git2` only. Weights of `16_key_files_report` and the `22_project_health_report` formula
verified verbatim. Localization piloted on `01_summary.txt` only (Q12). Review fixed an
I3 narrowing (`10_docker.txt` used the weaker redactor and leaked `DATABASE_URL`).
Cancellation is checked between reports only (Q13, accepted). 139 tests (run #48,
`cab79df`) — 2026-07-24.

---

### S8 — Archiving (`homedeck-archive`)

**Goal.** Build the final ZIP or set of parts.

**Scope.** Deflate level 6; 512 MB hard / 500 MB target / 8 MB reserve; logical groups;
split and rebuild when a single ZIP exceeds the limit; `ARCHIVE_SET_MANIFEST.json`,
`RESTORE_INSTRUCTIONS.md`, path-traversal-safe restore; `27_archive_plan.md/.json`.

**Acceptance.** Single ZIP, split set, restore round-trip; a malicious member path is refused.

**Status.** `classify_archive_group` ports **14** legacy groups (not 13: includes
`60_assets_and_binary_docs`, `70_data_and_exports`, `80_other_project_files`,
`90_other`); First-Fit by group with deterministic ordering; three-pass re-plan with one
`on_plan_ready` hook; post-write limit check falling back to split; cancellation per
member; `restore.rs` with lexical component checks and `enclosed_name()` (a Rust function
replaces `restore_archives.py`). 43 tests. First-Fit Decreasing not done (Q14). Later:
user-selectable format (ZIP default, 7z, Q32), 7z declared one-directional (Q46), Unix
modes preserved in ZIP (2026-09-06), RAR through RARLAB's tool (Q54) — 2026-07-24.

---

### S9 — Pipeline orchestrator (`homedeck-engine`)

**Goal.** Assemble the eight-step pipeline.

**Scope.** Plan → copy → structure → git → text dump → analytics → manifest → archive;
developer context header; progress over a channel; cancellation between and inside steps;
history and snapshot only on success; staging cleanup; user include/exclude overrides.

**Acceptance.** Full export matches legacy golden output; cancellation at each of the
eight steps stops cleanly without corrupting the baseline; ≥50k files within the
performance budget.

**Status.** `orchestrator::run_export` is the single entry point. New steps: copy
(filtering the plan, no second walk), structure, git report (read-only `git2`), text dump
(six-encoding fallback via `encoding_rs`, an honest approximation). Analytics is the only
place `scan_project` runs. Storage glue writes a run every time and a snapshot only when
`successful = !cancelled && !token.is_cancelled() && copy_stats.errors == 0` (I6).
Steps 7–8 and history always run, even after cancellation (legacy guarantee). Staging is
cleaned by an RAII guard on every exit path. 79 tests plus a `#[ignore]` ≥50k-file smoke
test (~155 s in release then) (run #50, `8ef3159`). Done in one task with S8 by owner
instruction — 2026-07-24.

---

## 3. Interface tranche

### S10 — CLI / headless

**Goal.** Use the core without a GUI — CI/CD and automation.

**Scope.** Binary `homedeck` (`clap`): `export`, `preview`, `scan`, `history`, `doctor`;
flags `--preset`, `--profile`, `--safe-mode`, `--diff`, `--budget`, `--out`, `--json`;
exit codes 0 success, 1 error, 2 bad arguments, 3 critical secrets found.

**Acceptance.** Headless export passes in CI on three OSes; `--json` is schema-stable
(versioned).

**Status.** The five commands plus, by owner decisions 2026-07-28/29: `sanitize`,
`completions`, `verify`, `explain`; later `handoff`, `mcp`, `init --hook`, `settings
export|import`, `ask`, `key` (2026-08-06 to 2026-09-12) and `onefile` (2026-11-28, Q55).
Published contracts with their own modules and tests: exit codes (a real failure always
outranks "secrets found"; code 2 is explicit); `--json` with `schema_version` and a
`command` discriminator, flattened payload, machine output on stdout only. Four
configuration layers, narrowest wins: defaults → global settings → `.codepack.toml` (now `.homedeck.toml`, the old name still read; Q6) →
flags, with a preset applied just before the flags.
`scan` forces safe mode to `full` (it answers "are there secrets in my project", not "is
my bundle clean"). `preview` writes nothing (`homedeck_engine::plan_export`). `--budget`
accepts `200k`/`1M` or a model name. Unknown presets and profiles are errors. `--out`
inside the project is refused (I2). Since 2026-11-28 the default save location is the
user's Desktop (Q56); before that the CLI defaulted to the project's parent directory. 26 end-to-end tests run
the real binary with `HOME`/`APPDATA` redirected; CI runs a headless release export and
an exit-code contract check on all three OSes — 2026-07-25.

---

### S11 — Tauri shell and UI

**Goal.** A cross-platform graphical interface.

**Scope.** Tauri v2 commands and progress/log events; the eight legacy wizard steps
(Project → Settings → Security → Preview → Log → Result → History → Analytics); a preview
tree with included/excluded/warning and manual overrides; tray, watch mode, themes, UI
zoom; RU/EN without restart; no direct filesystem access from the UI.

**Acceptance.** E2E smoke on three OSes (pick project → preview → export → open result);
cancelling a long export from the UI works and leaves nothing behind.

**Status.** `apps/desktop/src-tauri` (crate and binary `homedeck-desktop`), a second
entry point over the engine, beside the CLI. Commands and events typed by the frontend's
`ui/src/api/types.ts`. Isolation is by **capabilities**: `capabilities/default.json`
grants the webview no filesystem, shell or HTTP permission; the CSP admits no remote
source. Exports run on a background thread with a run id registered before start, so
cancellation works before the first step. `.codepack.toml` moved into
`homedeck-core::config::project` so both front ends read the same file. Bundle reports
(dashboard, overview, …) are opened by extracting the bundle (path-traversal safe) next
to the archive. 6 E2E tests cover both acceptance items (full wizard pass with real
archive and history; cancellation leaves no staging and keeps the previous baseline).
Tray is deliberately minimal (no legacy "quick export" without preview) — 2026-07-25.

**Addenda.**
- 2026-07-27: frontend redesign (owner request) with a hand-written design system; four
  functional defects fixed (zoom not applied, watch not started, step events dropped,
  result folder lost) and five more found by running the app.
- 2026-09-12: the window fits its monitor (`window_fit`: configured size is a ceiling,
  centred in `Monitor::work_area`); `Config::ui_zoom_auto` derives a scale that only ever
  shrinks; `Ctrl +/-/0`, `Ctrl`+wheel and status-bar controls. `pnpm desktop:dev` fixed
  (it had never run).
- **2026-11-28: frontend rewritten in React 19 + TypeScript + Vite + Tailwind CSS v4 +
  zustand** (replacing Svelte 5), with a **module system**: a module switcher in the top
  bar, each module a horizontal workspace of cards; module 1 "Pack" is the existing
  export product, module 2 "System" shows read-only lists of running processes and
  occupied ports from the new crate `homedeck-system` (Q57). Dark and light monochrome
  themes whose palette shifts slightly per module; a vitest suite run by `cargo xtask
  gate`. The backend commands, events and the single typed client module are unchanged
  in role.

---

## 4. Value and Release tranches

### S12 — Human-oriented results

**Goal.** Results useful to people, from juniors to non-technical stakeholders.

**Scope (§B.9).** A "what is this project" overview (HTML/PDF); "explain in plain words"
in the dashboard; a team review mode with a reviewer checklist and `file:line` links; an
onboarding track; an interactive dashboard (filters, search, Mermaid); SVG/PNG diagram export.

**Acceptance.** A person without code access understands from the report what the
project is, how healthy it is and where the risks are.

**Status.** Partial. `homedeck-reports::humanize` synthesizes only from counters and
already-computed structures — never raw finding text (I3) — and feeds both
`PROJECT_OVERVIEW.html` (self-contained, `@media print` instead of a PDF library) and the
dashboard's "Explain in plain words" section. `ONBOARDING_GUIDE.md` and
`REVIEW_CHECKLIST.md` (file-level diff summary). Inline JS filter/search on the
dashboard, no libraries, no CDN. Desktop `open_bundle_report` with three thin commands.
Not done: Mermaid rendering and SVG/PNG export (Q19), `file:line` links (Q20). PDF
rendering is closed for good: `@media print` is the answer — 2026-07-25.

---

### S13 — Direct AI integration

**Goal.** Close the "export → AI answer" loop without copy-paste.

**Scope (§B.8).** Send the assembled context to a model **only on an explicit user
action**; API keys only in the OS store (`keyring`); fully switchable; private by default.

**Acceptance.** No network in any scenario but an explicitly initiated send; the key never
reaches logs, history or the export.

**Status.** Done 2026-09-12, in two forms (owner decision 2026-07-27):
1. **Offline handoff** (`homedeck-ai`, no network, no key): `homedeck handoff <bundle>`
   and a Result-page card write `AI_HANDOFF.md` and print the command for a local agent
   (Claude Code, Codex).
2. **API path** (`homedeck-ai-api`, the one crate allowed to reach the network):
   Anthropic Messages API behind a vendor-neutral `AiProvider` trait; `homedeck ask
   <bundle>` (`--dry-run` shows the plan; the answer is appended to `AI_ANSWER.md`) and
   `homedeck key set|status|clear` (key from stdin only, never a flag; no `key show`);
   a settings section and an ask card in the app. Three gates before a send:
   `ai_api_enabled` (off by default), a stored key, and no critical findings unless
   explicitly overridden (refusal exit code 3); `None` ("not scanned") is never shown as
   `Some(0)`. The check runs before the key is read.

The `network isolation` gate step enforces I1: only `homedeck-ai-api` may declare an HTTP
client, and only `homedeck-cli` and `homedeck-desktop` may depend on it. A third surface,
the **MCP server** (`homedeck mcp`, stdio JSON-RPC, tools `homedeck_preview`/`_scan`/
`_explain`/`_export`), lives inside `homedeck-cli` and uses no network (2026-08-06).
TLS: `rustls` with roots from the OS store via `rustls-native-certs` (2026-09-13; the
earlier `native-tls-no-default` choice selected no provider, so every HTTPS request would
have panicked). Not done: a complete live exchange with a provider (needs a real key);
cancelling a send (`ureq` has no in-flight abort).

---

### S14 — Packaging, signing, distribution

**Goal.** One-click installation on three OSes.

**Scope.** Tauri bundler: MSI/NSIS, DMG, AppImage/deb; Windows code signing and macOS
notarisation; `SHA256SUMS.txt` and release artifacts; auto-update (optional, Q1).

**Acceptance.** A fresh machine of each OS installs and runs the app without security
warnings; checksums published.

**Status.** Partial (pulled forward piece by piece by owner decisions):
- **Windows NSIS** (2026-07-26): `cargo xtask package`, `installMode = currentUser` (no
  elevation), Programs-list metadata (publisher, category, homepage, descriptions).
  Since 2026-11-28 the installer shows a **consent page** the computer's owner must accept
  before installation proceeds. Since 2026-11-29 no installer is kept in the repository
  (Q44 reversed): `setup.exe`/`SETUP.txt` are untracked local output.
- **Linux** (2026-09-06): `.deb`, `.rpm`, `.AppImage` with per-distribution dependencies;
  Unix modes preserved (setuid/setgid/sticky and group/world-write masked on extraction);
  database under `$XDG_DATA_HOME`. Since 2026-09-07 the `.deb`/`.rpm` carry the CLI, its
  man page and bash/zsh/fish completions; the CLI is cross-built in `debian:12` so it
  runs on glibc 2.36. Packages are installed and run in `ubuntu:24.04`, `debian:12` and
  `fedora:41` containers in CI.
- **Checksums and releases:** `SHA256SUMS.txt` beside every bundle; `release.yml`
  publishes a GitHub Release on `v*` tags with `actions/attest-build-provenance` (Q48 step 1).
- **Antivirus hygiene** (2026-11-28): no executable packers, version metadata in the
  binaries and installer, checksums published, code signing recommended.
- **Icons** (2026-11-28): brand variants under `assets/brand/`; since 2026-11-29 only the dark one remains and every surface uses it.

- **macOS and signing** (2026-11-29): a `.dmg` leg in `release.yml` and a manual
  `package-macos.yml` check; Windows Authenticode and macOS signing/notarisation steps run
  only when their secrets exist; `SHA256SUMS.txt.asc` when the GPG secrets exist (Q48).

Not done: a certificate and a signing key (the owner's to obtain; SmartScreen warns about
an unknown publisher, an unsigned `.dmg` needs right-click → Open); no auto-update, by
decision (Q1).

**Out-of-stage additions recorded here** (owner decisions):
- 2026-08-06: `homedeck scan --history` (every distinct blob once, 500-commit and 8 MiB
  limits reported), stable redaction labels (`Config::redaction_labels`, `<REDACTED:s1>`,
  numbered not hashed), `homedeck init --hook` and a composite `action.yml`; `scan
  --sarif` and `--fail-on <severity>` (Q25).
- 2026-07-30: archive format is the user's choice (ZIP default, Q32); documents split into
  internal and external.
- 2026-11-28: single-file export `homedeck onefile` (Q55); RAR output through RARLAB's
  tool (Q54).

---

## 5. Feature parity: legacy → new

The Core tranche is complete only at full parity. Reference: the legacy archive in git history.

| Legacy capability | Stage | Note |
|---|---|---|
| 8-step export pipeline | S9 | step order kept |
| Configuration (26 fields) | S1 | + legacy settings migration |
| Safe modes safe/balanced/full | S3 | suffix sets 1:1 |
| Secret redaction | S3 | |
| Security scanner v3 + SARIF | S3 | then strengthened |
| Stack detector (12 stacks) | S2 | + 5 systems stacks 2026-07-26 |
| `.exportignore` and include rules | S2 | syntax kept |
| Diff: 4 modes | S4 | git2 instead of subprocess |
| SHA-256 snapshots | S4 | |
| ~30 insight reports | S7 | file names kept |
| Export profiles (5) | S7 | |
| AI presets (5) | S1 + S7 | + `PR Review` (S10) |
| AI_CONTEXT / AI_PROMPTS | S7 | |
| HTML dashboard | S7 | |
| Archive + split + restore | S8 | |
| Export history | S5 | JSON → SQLite + import |
| Size in bytes | S6 | **unchanged** |
| Size in tokens | S6 | refined, never replaces bytes |
| Clipboard | S9/S11 | |
| Developer context | S9 | text-dump header |
| GUI: 8 pages, tray, watch, themes, zoom | S11 | 2026-07-25; cards in the Pack module since 2026-11-28 |
| RU/EN interface | S11 | 2026-07-25 |
| Installer | S14 | + Linux packages |

## 6. New capabilities: where they are built

| Capability (BLUEPRINT) | Stage |
|---|---|
| B.1 Provider signatures + entropy | S3 |
| B.2 Tokens beside bytes | S6 (+ `MODEL_CONTEXT_LIMITS` file loading 2026-07-25; consumer `--budget <model>`, S10) |
| B.3 Fit to budget | S6 (algorithm) + wired into the pipeline 2026-07-25 (`Config::token_budget`) |
| B.4 Cross-platform | S0 + S11 + S14 — resumed 2026-09-06 (Q21 closed); macOS packaging remains (S14) |
| B.5 CLI / headless | S10 |
| B.6 Artifact localization | S7 (pilot, Q12) |
| B.7 Project config in the repository | S10 (`.codepack.toml`, Q6) |
| B.8 Direct AI integration | S13 |
| B.9 Human-oriented results | S12 |
| B.10 Report plugins / typing / signing | S7 / S0 / S14 |

---

## 7. Cross-cutting requirements (every stage)

- **Privacy.** No network access except S13's API path, on an explicit action.
- **Source immutability.** The source project folder is never modified.
- **Cancellability.** Every long operation stops without corrupting state.
- **Golden references.** External formats (§D.5) stay backward compatible; a format
  change only with a `schema_version` bump and a recorded decision.
- **Performance.** Parallelism for I/O+CPU work; streaming of large files; the UI never blocks.
- **Tests.** New code is covered; tests are never deleted or weakened for a green gate.

---

## 8. Core hardening (2026-07-25, after S9)

A cross-cutting review of S0–S9 before S10. **Golden parity is now proven by execution**:
the legacy runs headless in seconds and produces 58 artifacts; references are committed
under `tests/golden/`, regenerated by `cargo xtask golden` (Python on the developer
machine only), compared by `crates/homedeck-engine/tests/golden.rs` on three fixtures.
The first run found seven real divergences (the export plan ignored safe mode; two
`PlanSummary` fields missing; walk order differed from `os.walk`; `00_project_profile.json`
missing; `detected_stack` lacked `package_managers`; two findings per line; redaction ate
the key name) — all fixed. `fit_to_budget` and `cleanup_old_runs` got callers
(`Config::token_budget`, `history_keep_last_n`). Q8–Q11 closed (legacy profiles file,
real `base..target` diff, retention, model-limits file).

## 9. Q16, Q7, Q15 (2026-07-25, after hardening)

- **Q16:** a key-name prefix is rejected when it contains a ≥16-character mixed-case
  alphanumeric run, so a secret containing `=`/`:` no longer leaks as a "key name".
- **Q7:** text/binary classification moved into `homedeck-core::classify` (sets unchanged,
  133/84/15).
- **Q15:** `aws-secret-access-key` signature bound to AWS's own field names, reporting only
  the value span; corpus precision stayed 1.000.
- CI runs on every branch (`branches: ['**']`).

## 10. Audit 2026-09-05

**Status.** Closed: all 40 findings resolved on `fix/audit-2026-09-05`. I2 moved into
`homedeck_engine::run_export`; I7 closed in three more places (foreign git trees, archive
volume names, `copy_project` no longer follows symlinks); exact placeholder recognition;
one extraction budget per archive set; the scan cache key includes the detector tables'
fingerprint. Three rules became mechanisms: the `report redaction` gate step, the
`ignored advisories` review, and an inventory test over the file-group classifiers.
Escalated to the owner: Q39–Q42. The audit text was deleted on 2026-09-08 as superseded.

## 11. Audit 2026-09-07

**Status.** Closed: every finding of the external audit (67 findings plus the owner's
logging and installer-duplicate requirements) resolved on
`fix/audit-2026-09-07-remediation` in 55 commits. Highlights: progress narration redacted
before sending (S-8); the activity log `LogSink`/`LogLine` with daily rotation and a
separate `homedeck-panics.log` (G-1); bundle-opening commands go through a
`ValidatedResultPath` type and a query that actually returns rows (S-1/S-2/T-1); the
extracted-bundle cache moved to `data_dir()` with age/size sweeping (S-9); `init --hook`
refuses a `core.hooksPath` outside the repository (S-11); the gate runs every section and
writes `target/gate-logs/` (G-2); 7z declared one-directional (Q46); every CI action
pinned by SHA with `persist-credentials: false` (S-4); `package-linux.yml` split out
(C-6); `release.yml` with provenance (C-7); `perf-smoke-weekly.yml` with a per-step
breakdown (T-3). The first real CI run found and fixed four process defects (macOS rejects
non-UTF-8 file names; artifact paths; CLI glibc on Debian 12; runner disk exhaustion).
Still open from this audit, each with a question: GPG/certificate signing (Q48), parallel
copy step (Q51), the desktop's shared SQLite connection and a two-process WAL test (Q58),
the desktop binary's glibc requirement (Q59), the Linux DMABUF and font checks (Q60). The
audit text was deleted on 2026-11-28 (Q52); the open items live in those questions.

## 12. Release 2.2.0 (2026-11-28)

Owner instruction 2026-11-28. Contents, each recorded in its stage above:

- CI fix: the weekly `perf_smoke` test dropped its own output `TempDir` before checking it.
- `homedeck onefile` — single-file export (Q55, S10).
- Default save location is the user's Desktop (Q56).
- RAR output through RARLAB's own `rar`/`Rar.exe` (Q54, S8).
- The desktop module system and the React frontend; module 2 "System" over the new crate
  `homedeck-system` — the one owner-approved `unsafe` exception (Q53, Q57, S11).
- Installer consent page and antivirus hygiene; new light/dark icons (S14).
- All documentation in English; the closed audit text removed (Q52).

**Status.** Shipped 2026-11-29 as v2.2.0. Also in the release: an audit pass (no source
file over 750 lines; shared `homedeck_core::display`; one bundle classifier in the CLI),
zip 9.9 and rusqlite 0.43 for the open RUSTSEC advisories, `cargo deny` fully green.
Built by a lead plus five parallel agents in separate worktrees, each branch reviewed
before merging. Full gate green; 1829 Rust tests and 123 frontend tests.

---

## 13. Release 2.3.0: modules, process control, the rename (2026-11-29 to 2026-11-30)

Owner instructions 2026-11-29: implement the improvements proposed after 2.2.0, then
resolve every open question as recommended, rename the product `homedeck`, widen test
coverage, and hand the Windows build to the owner for a manual test before any release.

**Status.** Released as v2.3.0 (2026-11-30). In it: process control in
`homedeck-system` through `VerifiedTarget`, protected session processes, refusal when
elevated, the suspended-process journal and Unix signal handling (Q62, Q63); the Disk,
Environment and Autostart modules (`homedeck-disk`, `homedeck-environment`); single-file
plan/tree/split/scope/clipboard and run comparison; readable `.7z`/`.rar` bundles;
mid-file cancellation for packing and export (Q31); no link window in the copy (Q43);
one history key for both front ends (Q65); `REVIEW_CHECKLIST.md` anchors (Q20); the
licence `MIT OR Apache-2.0` (Q61); the rule budget (Q22); a real-window E2E suite over
`tauri-driver` (`apps/desktop/e2e`, `e2e-linux.yml`); the product renamed `homedeck` with
settings, history, logs, the journal and the stored API key migrated from `codepack`.
Built by a lead (Claude Opus 5.5) and two senior subagents (Claude Sonnet 5.5), every
branch reviewed before merging. Every open question closed (`open-questions.md`).

After the owner's manual test of the Windows build (2026-11-29/30), on the same branch: the
window closes to the tray; a new install replaces the old one and removes an old codepack;
paths without `\\?\`; reversible per-user autostart switching; the system inventory
(`homedeck-inventory`, `homedeck inventory`, the Inventory module) with secrets only in
`SECRETS/`; "open the folder after saving"; help hints and a bilingual Guide module with
the main screens decluttered; no English in the Russian interface (coded errors, units);
consent version 3; one dark logo; the legacy archive moved to git history; up to five
senior subagents. Test coverage widened in every crate (domain crates 92–99% regions);
two rounds of code review fixed a link lost in migration, a redaction leak introduced by
an idempotence fix, credential-bearing configs reaching the readable inventory backup,
git trusting foreign repositories, and garbled Cyrillic from Windows console tools.

The first GitHub runs of this work (2026-11-30) found what one Windows machine could not:
the macOS gate lost its runner while process tests stopped helpers in the runner's own
process group (they now have a group of their own, and the gate job has a time limit); a
Windows-path test failed on Unix; four tests did not expect the hosted Windows runner's
administrator rights; the real-window suite knew five modules of seven and failed on its
own profile cleanup; `ubuntu-latest` had moved to an image without the WebKit driver
package; the disk-image check did not answer the licence prompt; and a stray line broke
the Linux install check. GitHub's push protection also rejected one fake test key written
as a single literal, so the unpublished commits were rewritten with it split.


## 14. Release 2.3.1: download links (2026-11-30)

Owner instruction 2026-11-30: recheck the project against the CI failures collected after
2.3.0, fix what is real, and let a reader of the README download a ready installer for
every operating system.

**Status.** The failures were infrastructure: GitHub did not allocate a macOS runner (the
rerun passed), an internal GitHub error, and the Ubuntu mirrors timing out inside a
package check (already worked around; every `apt-get` now also retries). Real defects
fixed: the release workflow's GPG step had lost its line continuations. New: each release
also publishes its installers under version-free names, linked from a README download
table through `releases/latest/download/`.

## 15. The Transcription module (2026-12-10)

Owner instruction 2026-12-10: bring the owner's standalone transcription tool (Python over
the CrispASR engine, outside this repository) into homedeck as its own module — MP3 and MP4
of any length to text in the tool's formats; one file or whole folders, one to ten at a
time, results on the Desktop or in a chosen folder with a folder per recording; a console
with live stages, machine load and progress; engine and model updates from the desktop on a
button; its own green-and-indigo style with grain. Decisions in `open-questions.md` (Q68).
Outside the S0–S14 order by that instruction, like the Inventory module before it.

**Status.** Built 2026-12-10, merged into `main` the same day, not yet released:
`homedeck-transcribe` (three-layer catalog, tools folder and install state, discovery,
model choice, CrispASR runner of 1–10 parallel jobs with stages, progress, ETA, GPU-to-CPU
fallback, keep-awake and cancellation that kills the engine; Markdown, text, HTML/PDF and
JSON in English or Russian; model comparison; resource monitor), `homedeck-transcribe-updates`
(I1's second exception: allowlisted HTTPS with per-hop checks, retries, resumable SHA-256
verified downloads, smoke-tested engine installs, rollback, speech-recognition news),
`homedeck-system` additions (`KeepAwake`, `HostCpuSampler`, `host_memory`, `GpuSampler`),
desktop commands and the Transcription module (its own dark green-and-indigo style with
grain), `homedeck transcribe run|status|updates|rollback`, consent version 4. Run for real on
Windows: a folder of three recordings two at a time, a cancel within a second, and an
update check against GitHub and Hugging Face. Built by a lead and four senior subagents.
A completion round the same evening added about 560 tests across the module (the two
crates, `homedeck-system`, the desktop commands, the CLI, `xtask` and the frontend) and
fixed what they and an independent review found: a quit or a Unix Ctrl-C mid-run no longer
orphans the engine; run folders a killed process left are swept after a week; an update
check no longer overwrites an install that finished meanwhile; downloads stop just past
their size; a same-version reinstall cannot lose the engine; the tools folder is always
absolute; the remote catalog's engine section is passed over instead of refusing the whole
catalog; a speaker number of `u32::MAX`, a malformed `ffprobe` answer and a non-object
comparison result are refused instead of panicking or passing. Not done: the real
Tauri window was not driven with the real engine (checked in the browser preview over the
mock backend); macOS and Linux run only in CI; a `.zip` engine archive is unpacked in
`homedeck-archive` without a cancellation check (bounded by its size limits); a smoke test
(at most two probes of 20 s) and an update check from the desktop cannot be cancelled.
Later the same day, on the owner's request: speech detection `off | sensitive | standard |
strict` and an optional ffmpeg speech clean-up (settings, `--speech`, `--clean-audio`,
comparisons), hints on film tracks and comparing models, and a light variant of the
module's look. Run for real on Windows with the installed engine in every detection mode.

## 16. The Telegram and Assistant modules (2026-12-11)

Owner instruction 2026-12-11: move ChatImport (the owner's Python archiver of Telegram
groups and channels) into homedeck and put an assistant over the archive. Decisions in
`open-questions.md` (Q69). Outside the S0-S14 order by that instruction. **The order of
work is T0, T1, T2, T5, T3, T4, T6**: the collector comes before the assistant, because
there is no downloaded history yet. The same work cut into seven days: `WEEK_PLAN.md`.

What holds throughout: the JSONL archive is the only truth about messages and everything
else (index, statistics, topics) can be deleted and rebuilt; notes and conversations are
the user's data and never share a file with anything derived; one writer at a time;
Telegram is only read; behaviour is ported, not architecture; every stage is useful alone.

### T0 — Decisions, reference, spike

Decisions recorded; golden fixtures generated from ChatImport with invented data; a
throwaway spike outside the workspace that answers what can be answered about `grammers`
without an account (licences, `libsql`, `Send`, iteration bounds, session storage).

**Status.** Done 2026-12-11. Decisions: Q69. Golden fixtures: 229 cases in eight sets
(records, state, layout, text normalisation, references, writer, trim, recover) under
`tests/golden/chatimport/`, recorded by running ChatImport's own code on invented data; a
second run gives the same bytes. The `grammers` spike says go; its findings, the risks and
the owner's live checklist follow Q69 in `open-questions.md`.

### T1 — `homedeck-chats`: the archive format

Read and write a ChatImport archive byte for byte: records, layout, `state.json`, atomic
writes, the month journal, recovery, trimming, integrity, export, `chats.toml`, references.
Done when every golden test and every crash-point test passes.

**Status.** Done 2026-12-12. `homedeck-chats`: records, parts, `state.json`, the month
journal, recovery, writer, store, text keys, references, `chats.toml` with edits that keep
comments, the archive lock, the root and its move, media names, trimming, the integrity check
with repair, the JSON export. All 229 golden cases are read by Rust tests; every step of a
rewrite is crashed and recovered. Deliberate differences from ChatImport: a refused append
changes nothing, a journal or a part that cannot be read now stops the work instead of being
taken for broken, an export refuses partial data (A1).

### T2 — Index, search and a read-only Telegram module

`homedeck-knowledge` (FTS5 trigram index, incremental indexer, query language, periods),
desktop commands, the Telegram module's Overview, Search, Data and Settings slides, the
demo archive, `homedeck knowledge search|context|reindex`. Goal: p95 under 300 ms on a
synthetic archive of a million messages.

**Status.** Done 2026-12-12. `homedeck-knowledge`: the index, the incremental pass, the query
language, periods in three languages; `homedeck knowledge search|context|reindex`. On a
million invented messages: built in 197 s, p95 of a search 269 ms. Desktop: the Telegram
module (Overview, Search, Data, Settings) in English and Russian, the indexer's thread, the
demo archive, the Guide on `F1`. `topic:` and `lang:` are parsed and answered with "not
available yet" (topics: T4). Not done: ten queries compared by hand with ChatImport's own
search, for lack of a real archive.

### T5 — The collector

`homedeck-telegram`: gateway, sign-in, session, workers (head, catch-up, live, tail),
router, recheck, FloodWait, disk guard, supervisor; `network isolation`, I1 and I11; tray;
Library slide and the sign-in wizard; `homedeck telegram`. Done when every test on the
scripted gateway passes; the live check belongs to the owner, who has the account.

**Progress, 2026-12-12 (not finished, so no status yet).** The engine, `homedeck-telegram`, is
complete on a scripted gateway: every engine test of the guide's §16.3, the ChatImport
defects A2, A3, A4 and SEC-1 to SEC-3 not carried over, I1 and I11 enforced. The `grammers`
gateway is only compiled; it has never met Telegram. Left for day 5: the sign-in wizard, the
Library slide, the tray, `homedeck telegram`, `api_hash` in the credential store, and the
owner's live check.

**Progress, 2026-12-15 (day 5; no status until the owner's live check).** In the application:
`api_hash` in the OS credential store (`homedeck_telegram::credential`), `TelegramHost` and
the desktop commands (settings, sign-in by phone, code and password, sign-out that works
offline, start/stop, pause/resume per chat or all, the library), the sign-in wizard, the
Library slide, the collector on the Overview, the account's keys on Settings, pause/resume
and the state in the tray, start at launch when collection is on, stop on exit and on
signals. `homedeck telegram status|login|logout|dialogs|library` with exit code 4 while the
window holds the archive. Not done: `homedeck telegram run|recheck|trim|backfill|check|export-json`
(the guide's §13.1; `run` needs a graceful Ctrl-C on Windows, which the CLI has no handler
for), the dialog picker and per-entry resolution status on the Library slide, and the
owner's live check.

**Progress, 2026-12-16 (the rest in code; no status until the owner's live check).**
`homedeck telegram run [--once] [--chat]` with a graceful Ctrl-C on every OS (`interrupt`),
`recheck`, `trim` (a preview until `--yes`), `backfill --deeper`, `check [--repair]`,
`export-json` and `import-chatimport`; the archive's upkeep in the window (trim, dig deeper,
recheck, repair), the dialog picker and each library entry's lookup on the Library slide. Dig
deeper now reopens from the floor, as ChatImport does, so a trimmed range is fetched again (it
used to skip it). A recheck answers at once instead of outwaiting the command's timeout. Left:
the owner's live check (the twelve points after Q69).

### T3 — The assistant

Provider-neutral chat types, Anthropic and OpenAI-compatible providers with tools and
streaming, the demo provider, the tools over the archive with the privacy pipeline, the
agent loop, the Assistant module, consent version 5, `homedeck assistant`, MCP tools.

**Progress, 2026-12-15 (not finished, so no status yet).** Built and tested on fakes and on a
loopback test server: the neutral chat types and the two traits (`homedeck-ai`); the OpenAI-
compatible and Anthropic chat providers with tools and streaming, the SSE parser, a transport
with the host policy, retries and cancellation between lines, and a credential entry per
profile (`homedeck-ai-api`); `homedeck-knowledge::tools` with `list_sources`, `resolve_period`,
`search_messages` and `get_context` behind the privacy pipeline; the offline crate
`homedeck-assistant` (loop, conversations, sent log, compaction, citations, no-tools mode, the
demo provider); `homedeck assistant ask|profiles`, `homedeck key --profile`; the desktop
commands and events; the Assistant module (Chat and Models), the safe renderer and consent
version 5. The guide's tests for §16.5 and §16.6 pass, and so does the privacy test over a fixture
archive with names, telephone numbers, an e-mail address and a secret. Not done: the owner's live
check of one cloud and one local profile (no real provider was ever called); the MCP tools
(day 7); the tools `get_thread`, `message_stats`, `search_notes` and `save_note_draft`, the
Knowledge slide and "Save to knowledge", which belong to T4; the names of `u3 (Ana)` shown on
screen. Deliberate differences from the guide are listed in the report of the day.

**Progress, 2026-12-16 (no status until the owner's live check).** The MCP tools
(`telegram_list_sources`, `telegram_resolve_period`, `telegram_search`, `telegram_context`,
`telegram_thread`, `telegram_stats`, `knowledge_search_notes`; `save_note_draft` is never
offered), the T4 tools (`get_thread`, `message_stats`, `search_notes`, `save_note_draft`), the
Knowledge slide and **Save to knowledge**, and pseudonyms shown as `u3 (Ana)` on the screen
only. Left: the owner's live check of one cloud and one local profile (§16.12 of the guide).

### T4 — The knowledge base

Topics, threads, duplicates, statistics, notes, saved queries, marks and knowledge packs.

**Status.** Done 2026-12-16. `homedeck-knowledge`: discussions (`threads.rs`, union-find over
replies, forum topics and a sender's run within three minutes, incremental and recomputed),
duplicate fingerprints (`dupes.rs`, FNV-1a, "hide duplicates" on by default in the tools as
Appendix C says), statistics (`stats.rs`), topics (`topics/`, `topics.toml` edited keeping
comments, `topic_hits` recomputed on a new hash), `userdata/` (`knowledge.sqlite`: notes with
sources and validity, saved queries, labels; forward-only migrations), `packs/` (create, move
out with the floor raised to `packed`, export and import through `homedeck-archive` with a ZIP
link scan and every checksum checked, verify, the mount registry, merge back) and
`SearchSources`/`toolbox_over_everything` so every search and the assistant see the mounted
packs and the notes. `homedeck knowledge notes|packs`, the window's commands, the Knowledge
slide, packs on the Data slide. Invariant I12 (a note is written only by the person). Not done:
notes are not written into a pack as `notes/*.md` (import accepts them), packs are indexed
without topics (a `topic:` query skips them and says so), labels have no screen yet.

### T6 — Media and the move

Media downloads, import of ChatImport's settings, README and CHANGELOG, `NEW/` deleted.

**Progress, 2026-12-16 (no status until the owner has moved).** Media downloads were in the
engine since T5 (SEC-1, SEC-2 fixed); the Settings slide now chooses them. The import of
ChatImport's settings (`homedeck_telegram::import`, the Settings slide and `homedeck telegram
import-chatimport`), each with a preview; the move and the way back in the README; CHANGELOG;
`NEW/` deleted (it stays in git history: `git archive e2463be NEW`). Left for the owner: the
switch-over of §14.5, the check of the way back on a copy (§14.6), and archiving the
ChatImport repository after two to four weeks (§14.7).

### T7 — Later, each item its own owner decision

Semantic search, a digest on a button, facts with an expiry date, other sources.

## 17. HomeDeck Server (2026-12-20)

Owner instruction 2026-12-20: a server on a dedicated laptop that collects chosen Telegram
chats in full and keeps following them, understands their content (voice, pictures, links),
searches and analyses it, answers questions through a model with read-only tools (also over
MCP), publishes digests of hot topics to the owner's channel after the owner approves them,
is run from a Telegram bot and a CLI, and comes back by itself after a power-off. The
specification is `server/docs/SPEC.md`; decisions in `open-questions.md` (Q70). The code
lives in `server/`, a separate Cargo workspace beside this one, with Python services in a uv
workspace. Outside S0–S14 and T0–T7 by that instruction. **The order SV0 → SV6 is binding.**

| # | Stage | Acceptance (spec §11, abridged) |
|---|---|---|
| SV0 | Server prepared (Windows, WSL2, Docker, GPU, power, remote access, backup) | `nvidia-smi` in a container; Docker up after a reboot without a login; SSH over Tailscale; a first Kopia snapshot |
| SV1 | Collection and control: collector, indexer, control API, bot, `hdctl`, Postgres, NATS | sign-in; a large chat downloaded with FloodWait handled; a new message in Postgres within 60 s; edits and deletions reflected; archive on the Windows folder checked; wake-up summary after a power-off; a stranger gets no answer and an audit row |
| SV2 | Search, model, MCP: FTS + trigram + vectors, enricher, LiteLLM + Ollama, agent | search with a period ≤ 1 s; answers with checked citations; MCP from the working laptop; provider fallback; a `local_only` chat never reaches a cloud model |
| SV3 | Media and links: transcriber, vision, linker, GPU lock, night queue | voice, screenshot text and article text found by search; SSRF refused; never two GPU jobs at once |
| SV4 | Hot topics and digests: archive fields, analytics, topics, interests, digest workflow | Sunday draft arrives; publish, remove item and rewrite work; no names; a missed Sunday is caught up |
| SV5 | Efficiency and quality: sketches, semantic cache, reranker, golden set, fitted weights | statistics grow with top-K; cache hit rate ≥ 30 % on repeated questions; golden-set accuracy tracked with an alert |
| SV6 | Knowledge and clean-up: facts with validity, summary pyramid, value-based clean-up, new sources | — |

**Progress, 2026-12-21 (no status yet: SV1's acceptance needs a Telegram sign-in).** The code of
SV1–SV5 is written; the full gate, server included, is green, and so are the tests against real
Postgres and NATS. The stack ran for the first time on the owner's PC without an NVIDIA card:
an invented chat went from the archive to the search and its link to the linker under one trace,
in 320 MB of memory. Every service logs its processes in one shape (`server/docs/logging.md`);
without a local model `local_only` chats are left out and that is said.

**Later on 2026-12-21.** The requirements of Q72 and Q73 are written, built and tested: backups in
volumes with a restore check, cleanup, storage in parts, the disk watch, the morning and weekly
reports, `hdctl doctor` and `hdctl check`, ratings, the spending guard, retention, secret reminders, the
Markdown export. The stack ran with them and `hdctl check` said "All works". Open: the full gate on the
merged state, everything that needs the owner's keys and the models, and a database tablespace on a
Linux host. The state between sessions is `server-handoff.md`.

---

*Update §1 and the `**Status.**` lines as work completes. When the plan and the code
disagree, the code is the fact and the plan the intent — and the mismatch is recorded.*

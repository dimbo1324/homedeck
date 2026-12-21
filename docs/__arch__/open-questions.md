# Owner decisions and open questions

> The log of decisions that constrain the project's future. A decision made in chat and
> not written here does not exist: the next session will not know about it.
>
> Translated to English and condensed on 2026-11-28 (Q52). Revised against the code on
> 2026-11-29: questions the code had already answered were closed, the decisions of the
> unreleased post-2.2.0 work were recorded, and every open question now carries a
> recommendation, an implementation sketch and a rough effort. Question IDs (`Q1`…) are
> stable and referenced from code — never renumber them.

**Contents:** [Decisions](#decisions) (chronological) · [Open questions](#open-questions)
(the work list, with recommendations) · [Closed questions](#closed-questions) (by ID).

**Target state** (owner, 2026-11-29). Before development pauses for about nine months, the
*Open questions* section is empty: each question is implemented or closed by an owner
decision, then moved to *Closed questions* with one line saying how and when. The
decisions log stays — it is the reasoning the next session needs.

---

## Decisions

### 2026-07-22 — Rewrite on Rust + Tauri

The Python + PySide6 implementation is replaced by Rust (core) + Tauri (desktop) +
TypeScript (UI), for cross-platform reach, performance without the GIL, static typing and
a smaller distribution. The old code is preserved in git history (`docs/__arch__/codepack-main.zip` until 2026-11-29) as
the behavioural reference; feature parity comes before anything new (`ROADMAP.md` §5).

### 2026-07-22 — Bytes stay, tokens are added

Byte sizes stay wherever they were; token estimates are added **beside** them. Invariant
I4; stage S6 reproduces byte values exactly, under a regression test.

### 2026-07-22 — Results are for people, not only for AI

Two audiences: AI assistants and people from senior developers to non-technical
stakeholders. Stage S12 exists because of this.

### 2026-07-22 — Development by AI agents

About 90% of tasks are done by AI agents; the rule infrastructure (`.ai/`, `.claude/`,
`.codex/`) is part of the product's development, with a mandatory orientation ritual and
a gate-checked, generated `AGENTS.md`.

### 2026-07-22 — Documentation language *(superseded)*

Originally all documentation, rule modules and agent reports were Russian. Rule modules
switched to English the same day (`.ai/CHANGELOG.md`); internal documents switched to
English on 2026-11-28 (Q52). Owner reports in chat remain Russian.

### 2026-07-22 — Settings paths resolved by hand, without `directories`

`codepack-core::paths` resolves settings/log locations (BLUEPRINT §D.4) from environment
variables. `directories` pulls `option-ext` (MPL-2.0); the owner chose to avoid the
dependency rather than allow a copyleft licence. `layout()` is a pure function tested for
all three OSes on any host.

### 2026-07-23 — `cargo-deny` allows wildcard versions for workspace path dependencies

`deny.toml` sets `[bans] allow-wildcard-paths = true`. A path dependency is pinned by the
working tree itself; the wildcard check targets crates.io dependencies, which stay denied.

### 2026-07-23 — `*.egg-info` really matches as a glob

The Python stack's `*.egg-info` entry is matched as a glob. In legacy it was compared as an
exact name and never fired; reproducing the intended meaning is a deliberate deviation,
and a golden divergence on such a directory is expected.

### 2026-07-25 — Golden parity is proven by running the legacy

Parity is confirmed by **executing** the old program and comparing its real output, not by
reading its source: all machine-readable artifacts plus the full list of archive member
names; Markdown/txt reports by presence only; timestamps and absolute paths normalized.
References are committed; `cargo xtask golden` regenerates them (Python on the developer
machine only); CI never runs the legacy.

### 2026-07-25 — `28_export_plan.json` restores two missing fields

`PlanSummary` regains `estimated_included_size` and `skipped_dirs_count`. Their absence
had been justified by a byte formatter that did not exist yet; S6 shipped it, so the
reason expired. Restoring a contract is not a change: no `schema_version` bump.

### 2026-07-25 — Product name `codepack` (closes Q5)

Final. The name is in every crate, CI, document and the remote; "Desktop" contradicts a CLI
and cross-platform reach.

### 2026-07-25 — Core crates are not published (Q3)

`codepack-*` crates stay internal; publishing would freeze an API that is still moving.
The `cargo publish` deny in `.claude/settings.json` stays.

### 2026-07-25 — Monetization is not decided at the core stage (Q4)

No feature is marked paid and no tiers are designed in; revisit at S12 (raised there, still
undecided).

### 2026-07-25 — Core hardening scope before S10

Before S10: wire the token capabilities, move duplicated classification constants to core
(Q7), retention and history import (Q10), export profiles (Q8), real `base..target` diff
(Q9), model-limits file (Q11), the AWS-secret signature (Q15), a real `redacted_count`.
Deliberately not now: in-report cancellation (Q13), First-Fit Decreasing (Q14), full
artifact localization (Q12).

### 2026-07-25 — Decisions after the hardening pass

- **Q16:** fix the I3 leak with a narrow prefix check rather than abandoning legacy
  redaction; I3 stays absolute.
- **Q7 and Q15:** a separate task before S10.
- **Q13:** closed as an accepted deviation — pipeline-level cancellation is enough.
- **Q12, Q14:** stay deferred.

### 2026-07-25 — `.codepack.toml`: an unknown key is an error

Parsed with `deny_unknown_fields`. A silently ignored `safe_moed = "safe"` would make a team
believe it exports safely when it does not. A file written for a newer version may not
load in an older one; acceptable, since the file lives beside the code that defines its
version.

### 2026-07-25 — `scan` looks wider than export

`codepack scan` forces safe mode to `full`: scanning only what an export would include
always answers "clean", because safe mode already removed the dangerous files. Exit code 3
from `scan` means "the project contains critical secrets", not "the bundle is unsafe".
Ignore rules still apply.

### 2026-07-25 — S12 results

S12 is partial; Mermaid rendering/diagram export (Q19) and `file:line` links (Q20) are
recorded as questions. Q4 and Q12 unchanged; the three new S12 reports are English like the
rest of the non-pilot catalogue.

### 2026-07-25 — `cargo-deny`: accepted unmaintained advisories and licence exceptions

After S11 added the tray and watch mode, `cargo deny check` failed. The owner approved
targeted exceptions in `deny.toml`: 16 RUSTSEC "unmaintained" advisories, all transitive
(5 `unic-*` via `urlpattern → tauri-utils`; 10 GTK3 binding crates via
`tray-icon`/`muda`; `proc-macro-error` via `glib-macros`), none with a safe upgrade; and
licence exceptions for 6 transitive crates (`cssparser`, `cssparser-macros`,
`dtoa-short`, `option-ext`, `selectors` — MPL-2.0 via `wry`; `notify` — CC0-1.0). Revisit
if Tauri moves the tray to GTK4 or `urlpattern` drops `unic-*`. The reasons were later
rewritten for Linux reality (audit 2026-09-07, S-3).

### 2026-07-26 — Build scope narrowed to Windows 10/11 *(superseded 2026-09-06)*

CI, build and installer for Windows only; cross-platform code commented out with
`TODO(cross-platform)` rather than deleted, so returning was a day's work. Reversed on
2026-09-06.

### 2026-07-26 — Windows installer pulled forward from S14

An NSIS `.exe` now, out of stage order; signing, notarisation and auto-update stay in S14.
`installMode = currentUser`: no administrator rights. Unsigned, so SmartScreen warns.

### 2026-07-26 — Automatic formatting is mandatory

`rustfmt` for Rust, Prettier for the frontend and markup; `cargo xtask fmt` runs both; a
tracked `.githooks/pre-commit` formats only staged files; frontend format checks are in the
gate. The one-off whole-tree reformat was its own commit.

### 2026-07-26 — Constant sets extended for systems code

The owner asked for OS-level sources (`torvalds/linux`). Legacy sets were **not edited**;
additions live in separate named lists (`SYSTEMS_TEXT_EXTENSIONS`,
`SYSTEMS_TEXT_FILENAMES`, `SYSTEMS_LANGUAGE_BY_EXTENSION`, `LANGUAGE_BY_FILENAME`) merged at
lookup, so "133/84/15 entries from the archive" stays literally true. Assembly, device
trees, linker scripts, `Makefile`, `Kconfig` are now text with languages; five new stacks.
Verified on a real 7,362-file kernel slice.

### 2026-07-26 — The installer registers as an ordinary Windows program

Bundle metadata (`publisher`, `copyright`, `category`, `homepage`, descriptions) and a Start
menu folder, so the app appears under Installed apps. Verified by a real silent install and
uninstall (HKCU uninstall key, shortcuts, clean removal).

### 2026-07-26 — `IgnoredDirMatcher` understands root-relative paths (closes Q23)

An entry without a separator matches a name at any depth; an entry with a slash matches
exactly one root-relative place. The Linux-kernel rule regained its build-output entries.
Side effect: Ruby's `vendor/bundle`, dead in legacy, now works — a deliberate, expected
divergence.

### 2026-07-27 — Hand-written frontend design system *(superseded 2026-11-28 by Q57)*

The Svelte UI used its own CSS variables and components, no CSS framework: the CSP admits
no remote sources, the dependency rule forbids a heavy library for a small need, and the
theme was written framework-free from S11. The React rewrite adopted Tailwind CSS v4 by
owner decision.

### 2026-07-27 — Drag-and-drop does not widen the webview's permissions

A folder can be dropped onto the window; the webview receives only a path string, exactly
what the folder dialog already gives, and the path goes back to Rust. No capability
changed. With several paths, the first is taken.

### 2026-07-27 — Script output degrades to ASCII; the console code page is left alone

`scripts/_toolkit/terminal.py` replaces unencodable characters with ASCII equivalents (`—`
→ `--`) instead of crashing on cp866; `SetConsoleOutputCP(65001)` was rejected because it
outlives the process. Text that must be exact (paths, commands) is written in ASCII.

### 2026-07-27 — `clean-project` refuses paths that do not decode

The deletion planner reads `git status` as bytes and decodes strictly; any non-UTF-8 path
refuses the whole plan. A replacement-character name would not match the protection rules
while `rmtree` would get the real one — fail closed.

### 2026-07-27 — S13 in two forms; Anthropic first, behind a trait (partly answers Q2)

API integration (key in the OS store, answer in the app) **and** an offline handoff to
local agents (Claude Code, Codex read the filesystem; sending them a bundle over HTTP is
pointless). Anthropic is the only provider, behind a vendor-neutral `AiProvider`. One
question, one answer, appended to `AI_ANSWER.md`; a summary and explicit confirmation
before sending.

### 2026-07-27 — A bundle with critical findings is refused by default

`SendPlan::check` refuses on critical findings; only an explicit, separate override
bypasses it. Missing scan results are a warning, not a refusal, but `None` ("not scanned")
is never collapsed into `Some(0)` ("clean"). The check runs before the key is read.

### 2026-07-27 — Platform TLS instead of rustls *(superseded 2026-09-13)*

`ureq` with `native-tls-no-default` (SChannel on Windows): corporate proxies keep their CA
in the OS store, and every rustls route pulled the Mozilla root list under
CDLA-Permissive-2.0, outside the licence policy. The chosen feature turned out to select
no TLS provider at all; see 2026-09-13.

### 2026-07-27 — Audit 2026-07-27: content redaction widened, structural detectors (closes Q18)

The text dump leaked secrets the scanner itself called critical, because content
redaction used only the narrow legacy keyword list. `redact::find_redaction_spans` now
uses the scanner's wider keywords, provider signatures, Telegram, URL passwords and HTTP
authorization — **not** entropy (too many false positives for silently rewriting
content). New `patterns::credentials` finds a URL password by **position** (between the
first `:` after `://` and an `@` before the first `/`/`?`/`#`/space) and `Basic`/`Bearer`
tokens. Legacy constant sets untouched; corpus precision 1.000, recall up; golden 3/3.

### 2026-07-27 — Audit 2026-07-27: findings 3–7

Poisoned mutexes in desktop state recover via `unwrap_or_else(into_inner)`, proven by a
test; `watch_clipboard_auto_update` implemented instead of removed; an unused clipboard
plugin removed; three files over 600 lines split; `AGENTS.md` trimmed to 29.0 KiB by
removing duplicated paragraphs. Finding 8 (S13 not wired) was unfinished work, not a defect.

### 2026-07-28 — Sterile copy (`codepack-sanitize`), out of stage order

A standalone action building a separate folder with comments stripped by **tree-sitter**
parsers (never regex) and code reformatted by a formatter found on the user's `PATH` (none
vendored), covering every detected stack with an honest list of what is not covered. It
**must** reuse `codepack-security`'s redaction and safety filter — never a second, less
guarded path out. New crate, CLI subcommand, Tauri command and page; artifact
`STERILE_COPY_REPORT.md/.json` with its own `schema_version`. Open details: Q24.

### 2026-08-05 — A date is never taken or shown without its time

Every dated fact is read and reported with hours, minutes, seconds and zone — for agents
and for the product. New rule module `09-time-and-timestamps.md`; `codepack-core::time`
no longer offers a date-only formatter; the git sections of `04_git_report.txt`,
`05_git_deep.txt` and `21_git_timeline_report.md` stamp each commit to the second
(committer date); desktop history shows the exact moment. No I5 bump: no contract artifact
changed. A deliberate deviation from legacy's `--date=short`.

### 2026-08-06 — Four capabilities in one task

- `codepack-ai` was split by an `api` feature so neither binary linked a transport
  *(superseded: the API half became `codepack-ai-api`, see Q41 and 2026-09-12)*.
- Redaction labels are **numbered, not hashed**: a truncated hash beside a secret is a
  verifiable commitment to it, which weakens I3. Labels are per bundle and order-dependent.
- `redaction_labels` is off by default, so every artifact is byte-identical when off; scope
  is the text dump and the git reports (widening to scan artifacts is Q34).
- Q25 closed with `--fail-on <severity>`, default `critical`.
- The hook does not block a commit when `codepack` is missing; it warns loudly (Q35).
- History-scan limits are visible in the report (Q36).

### 2026-08-06 — Paths are never compared as strings

CI failed twice on the same shape: a test compared a `git2` workdir path with a `tempfile`
path, and the Windows runner's `TEMP` is an 8.3 short name. Rule: compare canonicalized
paths on both sides, or compare what is really being checked.

### 2026-08-06 — MCP server: a third surface, not a third front end

`codepack mcp` lives inside `codepack-cli` and calls the same builder functions, because
`preview`/`scan`/`explain` are CLI decisions (configuration layers, forced `full` scan,
budget, report shapes). stdio only — I1 unaffected. A failed tool returns `isError: true`
inside a successful result so the model can read it; protocol faults stay JSON-RPC errors.
Not done: cancellation (Q37), MCP resources and prompts, handoff as a tool. Protocol
version fixed at `2025-06-18` (Q38).

### 2026-09-06 — The README promised more than the code: redaction and the archive

`README.md` said secrets never reach the archive. Copied files are byte-for-byte copies:
what keeps a credential out is the **selection** (safe mode), not content redaction, whose
real application points are the text dump and the sterile copy. Text corrected; behaviour
unchanged (Q39).

### 2026-09-06 — Cross-platform returns, and three audit decisions

The owner wants the program to run on many machines, including the team's. The 2026-07-26
Windows-only narrowing is reversed (Q21 diagnosed first). Q41: the API half of
`codepack-ai` moves out of the workspace (it compiled `keyring`/`ureq` everywhere for
unreachable code). Q40: `disclose_absolute_paths` defaults to off. Q42: settings
export/import is wired in. Q39 stays closed: copied content is not redacted.

### 2026-09-06 — Q21 closed

The only failing Unix test fed `safe_join` a `C:\Users\…` path: a backslash is a separator
only on Windows. `safe_join` now refuses any segment containing a backslash on every
platform. Three more defects surfaced once `--no-fail-fast` named every failure (formatter
lookup never tried the bare name on Unix; `05_git_deep.txt` printed an absolute path past
Q40; the bundle-wide path check searched two spellings instead of three). The gate now
annotates the failing section and each failing test, because a step's log needs admin
rights and an annotation does not.

### 2026-09-06 — Release 2.0.0

The first release of the Rust rewrite; `2.0.0-dev` → `2.0.0`. Not included, by name: code
signing and notarisation (needs a certificate), macOS and Linux installers (Linux followed
the same day), auto-update (Q1), the S13 API path, Q19/Q20/Q43. Gate green on three OSes,
1,553 tests, plus a ~50k-file perf run.

### 2026-09-06 — The performance test checks scaling, not one wall-clock number

*An assistant decision the owner may reverse.* The ignored 50k-file test failed at 317.7 s
against a 300 s ceiling set on a faster machine; run-to-run noise was 27%. The test now
measures 5k and 50k files in one run and asserts the ratio `< 20×` (observed 11.3×,
linear plus a constant), which catches a quadratic blow-up on any hardware; the absolute
ceiling stays as a backstop at 600 s (2× the measurement, the original rule). To reverse:
set the budget back to 300 s and keep the test red until a performance pass.

### 2026-09-06 — Two races on first database open

`migrate` read the schema version outside a write lock (rusqlite transactions are
DEFERRED), so two first openers both ran `CREATE TABLE`: now `TransactionBehavior::Immediate`
with a re-read inside. `PRAGMA journal_mode = WAL` bypasses the busy handler: now retried
until the file reports `wal`, with `busy_timeout` set first. Covered by an eight-thread
barrier test run twenty times.

### 2026-09-06 — Linux packages, Unix modes, XDG database

`bundle.targets = [nsis, deb, rpm, appimage]` with per-distribution dependencies; a CI job
inspects the built `.deb`. `copy::preserve_mode` keeps the source mode plus `0o600`;
extraction masks setuid/setgid/sticky. The Linux database moved from `$XDG_CONFIG_HOME` to
`$XDG_DATA_HOME/codepack`, migrated with its `-wal`/`-shm`, never losing history on failure.

### 2026-09-12 — S13 finished: the API path gets a command and a screen, I1 regains its exception

The owner chose "in the release build": `codepack-ai-api` returns to the workspace and both
front ends depend on it (rejected: an off-by-default cargo feature; a separate
`codepack-ask` binary). `keyring` 4.2's Linux backend is pure Rust over D-Bus — no new
system packages. The `network isolation` gate enforces two rules: only `codepack-ai-api`
may declare an HTTP client, and only `codepack-cli` and `codepack-desktop` may depend on it
— keeping any transport above the engine. The key is read from stdin only, terminal echo
is not hidden (that would need `unsafe` FFI or a crate) and the prompt says so; there is no
`key show`. Removed with the exclusion: `cargo xtask ai-api`, `ai-api-weekly.yml`, the
`format (ai-api)` gate section, the version-drift test. Not done: a live provider exchange;
cancelling a send.

### 2026-09-13 — Release 2.1.0

The tree carried two additions under the released 2.0.1 number (S13's API path, window
zoom); building `setup.exe` from it would repeat the "number describes one binary, bytes
another" defect. The owner chose 2.1.0 with a `v*` tag so `release.yml` publishes a public
GitHub Release. All branches except `main` deleted after fast-forward merges.

### 2026-09-13 — S13 could never have worked; rustls with OS roots

`ureq` 3 picks its TLS provider by `cfg(feature = "native-tls")`; `native-tls-no-default`
adds the dependency without the feature, so **every HTTPS request panicked** since
2026-07-27. Owner decision: `rustls` with roots loaded from the OS store via
`rustls-native-certs` (Apache-2.0/ISC/MIT) as `RootCerts::Specific`.
`rustls-platform-verifier` was rejected: it pulls `webpki-root-certs` (CDLA). Uses `ureq`'s
private `_ring` feature, guarded by a real-handshake test (run weekly, not in the gate).
OpenSSL left the graph on every target. `package-linux.yml`'s path filter now includes
manifests and the lock file.

### 2026-11-28 — All documentation in English; redundant documents removed (Q52)

Owner instruction: "Remove redundant documentation. Make all documentation current for
the project. All documentation must be in English." Internal documents translated and
condensed in place (file names, section numbers and question IDs kept); the closed
2026-09-07 audit text deleted, its open items recorded as Q58–Q60. The internal/external
audience split stays.

### 2026-11-28 — `codepack-system` may use `unsafe` (Q53)

The owner chose to build the System module directly over Rust's low-level OS interfaces.
`codepack-system` is the one approved exception to the no-`unsafe` rule: FFI modules only,
each `unsafe` block with a `// SAFETY:` comment.

### 2026-11-28 — Release 2.2.0 contents

Single-file export (Q55), Desktop as the default save location (Q56), RAR through RARLAB's
tool (Q54), the module system with the React frontend and module 2 "System" (Q57), the
installer consent page, new icons, and a CI fix: the weekly `perf_smoke` test dropped its
own output `TempDir` before checking it.


### 2026-11-29 — Module improvements after 2.2.0 (unreleased)

Owner instruction: implement everything proposed after release 2.2.0. The work was merged
into `main` unfinished, on the owner's instruction; the version is still 2.2.0 and there
is no tag. What remains is in `HANDOFF.md` §5–§7.

- **Module "System" is no longer read-only.** Lower/restore priority, suspend/resume, ask
  to close, kill, kill with child processes — each confirmed in the interface and
  reachable only through `codepack_system::VerifiedTarget`, which holds a process handle
  (Windows) or a pidfd (Linux), so a reused PID is never hit. System and critical
  processes, codepack's own family, other users' processes and unidentified processes are
  refused. This widens the read-only scope of Q53 and Q57; I1 is unchanged — sockets are
  listed, never opened.
- **Five modules:** Pack, System, Disk, Environment, Autostart (`Alt+1`…`Alt+5`). New
  read-only crates `codepack-disk` (usage, largest files, reclaimable directories) and
  `codepack-environment` (tool versions, variables with secrets masked, `PATH`).
- **Consent version 2** (first run and installer) covers process control and the new
  modules.
- **`.7z` and `.rar` bundles are readable** wherever `.zip` is, through one validated
  extractor (`codepack-archive::restore`). Supersedes Q46's write-only answer and Q54's
  read-back limit.
- Single-file export gains a plan without writing, a project tree, splitting by a token
  limit, a scope (all / uncommitted / since the last export), per-file overrides and a
  clipboard copy; `history --compare BASE TARGET` compares two export runs.
- Held for the owner: auto-update (Q1) and paid code signing (Q48).

### 2026-11-29 — No binaries in the repository (reverses Q44)

`setup.exe` and `SETUP.txt` were removed from the tree and are ignored; the gate's
`installer artifact` section accepts their absence; the vendored Inno Setup executable was
removed from the legacy archive. The owner builds Windows executables locally, and GitHub
Releases carry the published ones. Old blobs stay in git history — it is not rewritten.
`release.yml` gained a macOS `.dmg` leg and signing steps that run only when the signing
secrets exist.

### 2026-11-29 — The open list is emptied before a long pause

The owner plans to return in about nine months and wants the project finished and usable
meanwhile. Order: finish `HANDOFF.md` §5, then resolve every open question below —
implement it or close it by decision. The recommendations are the assistant's; each
becomes a decision only on the owner's yes. The context that shapes them: codepack is free
and open source, used by its author and by anyone who wants it, and it is not sold.

### 2026-11-29 — Random bytes come only from the OS generator; no hardware TRNG

The owner asked whether hashing or cryptography built on true (hardware) random numbers
would help. Decision: no true-random-number source is added.

- **Hashing stays deterministic — that is a contract, not a weakness.** Snapshot hashes,
  `.codepack-allow`/`--baseline` fingerprints (`codepack-core::allowlist`), `SHA256SUMS.txt`,
  golden references and numbered redaction labels all work *because* equal input gives
  equal output across runs and machines. Fingerprints need no salt or key: the secret is
  never an input, only the rule, the path and the already-redacted message (I3).
- **Wherever random bytes are needed, they come from the operating system's CSPRNG**
  (`BCryptGenRandom`, `getrandom(2)`, `getentropy`), which is itself continuously seeded
  from hardware entropy — the NIST SP 800-90 construction. A raw TRNG read directly (CPU
  instruction, USB device) can be biased or fail silently and is not on every platform; a
  remote quantum service would break I1. Today this already holds: TLS through
  `rustls`/`ring`, temporary names through `tempfile`.
- **The rule for any future code:** random bytes are taken only through `getrandom` (already
  in the dependency graph) behind one `codepack-core` function; a generator error fails the
  operation, never falls back; time, PIDs or `Math.random` are never a source. Seeded
  pseudo-randomness stays right for tests and fuzzing, where reproducibility is the point.
- **Not planned:** encrypted bundles (ZIP AES-256 would be the one feature needing random
  salts and IVs; ZIP AES leaves file names visible and `sevenz-rust2` has no AES). Users
  who need it encrypt the bundle with an external tool (`age`, 7-Zip). Wanting it later is
  a new question. A unique, non-secret id such as the desktop's `new_run_id` needs a
  counter or a UUID, not cryptography.

### 2026-11-29 — A lead and two senior subagents

Work is organized as a team of three: the main session is the tech lead and team lead
(Claude Opus 5.5, effort `high`); two senior-plus subagents, `codepack-senior-alpha` and
`codepack-senior-beta` (Claude Sonnet 5.5, effort `medium`), implement what the lead
assigns, one task at a time, each reviewed before the next. Their definitions are in
`.claude/agents/` with Codex mirrors in `.codex/agents/`; `CLAUDE.md` describes the
structure. The lead merges and runs the full gate; nothing is pushed or released until
the owner has tested the Windows build by hand.

Owner, later the same day, for the fixes from the manual test: «для реализации можно
задействовать не два, а пять мультиагентов» — three more definitions
(`homedeck-senior-gamma`, `-delta`, `-epsilon`), the same model and effort.

### 2026-11-29 — Every recommendation below is accepted; licence `MIT OR Apache-2.0`

Owner answer, 2026-11-29: «Принять все (рекомендую)». Each open question is resolved
exactly as its **Recommendation** says — implemented where it says implement, closed where
it says close — and moved to *Closed questions* as it lands. This includes the Q22 tier
move of the repository map. Q61: the licence is `MIT OR Apache-2.0`, copyright holder
`dimbo1324`. The lead builds the Windows installer for the owner's manual test; the
working copy is cleaned only after that.

### 2026-11-29 — The legacy archive leaves the tree

Owner instruction, 2026-11-29: «Удалить файл … codepack-main.zip и зафиксировать данное
изменение в системе контроля версий Git». `docs/__arch__/codepack-main.zip` is removed
from the working tree and stays in git history (last present at `5b531c6`); recovery is in
`.ai/project/14-legacy-reference.md`, and `cargo xtask golden` does it itself. Older
entries that call it preserved in the repository describe their own date.

### 2026-11-29 — The product is renamed `homedeck` (supersedes Q5)

Owner instruction, 2026-11-29: «homedeck - да, хороший вариант. Переименуй везде в проекте
homedeck, а сам репозиторий я потом перименую на гит-хаб». The product is growing into a
modular set of tools for everyday work on a PC, which "codepack" no longer describes;
`homedeck` reads as *home* (everything stays on the user's machine) and *deck* (the
interface is a deck of modules of cards). Candidates considered: `homedeck`, `hearthkit`,
`workhaven`; `hearth`, `deckhand`, `locus` were already taken on crates.io.

Scope: crates, binaries, the desktop identifier, environment variables, project files,
MCP names, scripts, CI, rule modules, assistant workspaces and current documentation.
Kept on purpose: history (the decisions log, `CHANGELOG.md` entries of past releases, git
history) and the legacy archive's file name, which name what existed then. A user's
existing settings, history database and project files keep working: the old names are
read as a fallback and the data directory is migrated. The GitHub repository is renamed
by the owner afterwards; manifests already point at the new URL.

### 2026-11-29 — Fixes from the owner's manual test

The owner installed the build and listed what to change (notes on their machine, read in
full). Decided and done the same day, each reviewed before merging:

- **The window closes to the tray.** Closing hides the window while a tray icon exists;
  "Quit" in the tray menu exits. Without a tray (headless, GNOME without AppIndicator)
  closing still exits, so the window can never become unreachable.
- **A new install replaces the old one.** An install over homedeck upgrades in place; an
  NSIS pre-install hook silently uninstalls an old per-user **codepack**, keeping its data
  (homedeck migrates it). This is what the owner asked for under "automatic update"; Q1
  stands — homedeck never checks the network for updates.
- **Paths** are shown without Windows' `\\?\` prefix (it was the cause, not an encoding fault).
- **Autostart is manageable**: per-user entries switch off and on reversibly (the OS's own
  disable mechanism, nothing deleted); machine-wide entries stay read-only; everything is
  refused while homedeck runs elevated.
- **System inventory** (`homedeck-inventory`, `homedeck inventory`, the Inventory module):
  a cross-platform, read-only record and backup of the computer before reinstalling or
  moving, adapted from the owner's script and written neutrally. Questions wait 60 s and
  default to yes; secrets only in `SECRETS/` and only with consent; never elevates, never
  uses the network.
- **Open the folder after saving**: `Config::open_folder_after_save`, default on, desktop only.
- **Interface**: main screens show short names only; every explanation sits behind a
  question-mark hint (tooltip, dialog, link into the Guide); a bilingual **Guide** module
  is last; key-letter badges are gone; no English shown when Russian is selected; one dark
  logo everywhere.
- **The legacy archive** left the tree (see that decision).
- Consent goes to version 3: autostart switching and inventory change what homedeck does.

### 2026-12-10 — A transcription module, and a second crate that may reach the network (Q68)

The owner asked for their standalone transcription tool (Python over the CrispASR engine,
kept outside this repository) to become a homedeck module, and decided its open points in
conversation the same day:

- **Network, for updates only.** A separate crate, `homedeck-transcribe-updates`, may
  reach the network — the second named exception to invariant I1 after
  `homedeck-ai-api`. Only on a button, never at start-up or on opening the module; only
  over HTTPS to an allowlist of hosts (GitHub and Hugging Face, and the hosts they
  redirect downloads to), each redirect checked against it; every file verified by
  SHA-256 before use; a new engine smoke-tested before it is switched to, and the previous
  version kept for a rollback. Only the two front ends may depend on it, as with the API
  crate. Q1 stands: homedeck never checks for updates of **itself**.
- **The engine never downloads by itself.** CrispASR can fetch models on its own
  (`--auto-download`, `-m auto`, `--hf-repo`, `auto` values of companion-model options).
  `homedeck-transcribe` passes explicit local paths only, under a test that the command
  carries none of those.
- **A model catalog in three layers**: built in (what was checked at release), remote (a
  file in this repository, fetched by the same button; a change to it passes the gate
  like code), local (added by hand in the interface). Data only, no commands; a model is
  offered only when the installed engine reports its backend (`--list-backends-json`).
  A model that needs a mechanism homedeck does not know still needs a homedeck release.
  The best model for a language is a measurement ("Compare models"), and the person's
  choice outranks the catalog.
- **Style.** The module keeps its own style: green and indigo taken from the owner's
  presentation video, with a grain texture. Dark in both themes at first; the owner asked
  for a light variant on 2026-12-10, so the light theme now shows the same hues on a pale
  mint ground with darker greens and blues for text and accents.
- **Quality controls** (owner request 2026-12-10, after dropped phrases and two-speaker
  results on real recordings). Speech detection `off | sensitive | standard | strict`,
  where `standard` gives the engine exactly the arguments it had before, so saved settings
  and old scripts keep their results; the levels move the installed CrispASR's `-vt`,
  `-vspd`, `-vsd` and `-vp` (read from its `--help`, 0.8.58). An optional speech clean-up
  is a stock ffmpeg filter chain (`highpass`, `lowpass`, `afftdn`, `dynaudnorm`) on
  extraction; it does not separate music from voices. Both are settings, CLI flags and
  comparison options.
- **Platforms.** Written for Windows, macOS and Linux (CrispASR publishes builds for all
  three); run for real on Windows only, so far.
- **Tools folder.** The existing one is reused (`HOMEDECK_TRANSCRIBE_TOOLS`, then the
  tool's own `TRANSCRIBE_TOOLS`, then `~/tools/transcribe`), changeable in the module.
- **Parallelism.** One to ten files at a time, default one, with a memory forecast and a
  warning, no hard cap.
- **Input.** One file, several, or folders searched for MP3, MP4, M4A, WAV and MKV,
  subfolders included by default. One language per run, overridable per file. A recording
  longer than a 16 kHz mono WAV can hold (about 37 hours) is refused with the reason; a
  recording is never cut, which would renumber its speakers.
- **Output.** The Desktop by default, or a chosen folder: one file gets
  `<destination>/<name>/`, several get `<destination>/homedeck-transcripts_<UTC time>/<name>/`,
  each holding the Markdown, text, PDF and JSON and the engine's log.
- **CLI.** `homedeck transcribe` as well.
- **`homedeck-system`** gains a keep-awake guard (per OS) and GPU load (Windows).

Settled by the lead in the completion round the same evening, under the owner's
instruction to finish autonomously (the owner may revisit it): **the remote catalog's
`engine` section is passed over, not refused.** The remote layer is this repository's own
`crates/homedeck-transcribe/catalog/models.json` on `main`, so refusing a remote catalog
whose engine section differs from a client's built-in one would have cut every older
install off from model updates the first time a release changed that section. The engine's
source and arguments still come only from the built-in or the local layer.

### 2026-12-11 — The Telegram and Assistant modules, and a third crate that may reach the network (Q69)

The owner asked for ChatImport (their Python archiver of Telegram groups and channels) to
move into homedeck, with an assistant that answers from the archive on top, and accepted
every recommendation of the implementation guide the same day. The guide itself is in
Russian and is not a repository document; its decisions are restated here, under the
guide's own labels.

- **Place in the plan (D1).** Outside the S0–S14 order by the owner's instruction, like
  Inventory and Transcription: `ROADMAP.md` §16, sub-stages T0–T7. The owner chose the
  order **T0, T1, T2, T5, T3, T4, T6**: the collector before the assistant, because no
  ChatImport history exists on disk and the assistant would have nothing to read.
- **Network (D2).** A new crate, `homedeck-telegram`, is the third named exception to I1,
  and the first that runs in the background rather than once per button. Its conditions:
  collection is **off by default** and starts only from a button, after a sign-in; its
  state is always visible (module, tray) and one click pauses it; it speaks MTProto to
  Telegram's servers only and holds no HTTP client; only the two front ends may depend on
  it. The `network isolation` step must learn about `grammers-*` and `tokio`, which the
  list of HTTP clients does not see.
- **Telegram is read-only (new invariant I11).** The collector never sends, edits or
  deletes a message, never joins a chat and never marks anything read. Held by a test over
  the crate's sources.
- **Client library (D3).** `grammers`, pinned to an exact version, behind our own
  `TelegramGateway` trait so that a change of version or library touches one module. TDLib
  is the fallback if the spike fails.
- **What a model may see (D4).** `Config::ai_api_enabled` stays the main switch, off by
  default. Sender names never leave the machine: a model sees `u1`, `u2`, … per
  conversation. Secrets go through `redact_secrets`; telephone numbers and e-mail
  addresses are masked (on by default, switchable). Only found fragments are sent, never a
  whole chat (600 characters per fragment and 20 results per call by default). The
  interface always names the host and says cloud or local, and keeps a local record of
  exactly what was sent. The consent goes to version 5.
- **Archive folder (D5).** ChatImport's layout unchanged, `<Desktop>/ChatImport` by
  default, an existing ChatImport folder is offered, and a folder inside OneDrive is
  warned about. The format is a contract (I5): a line that was read is never serialised
  again.
- **Time zones (D6).** `jiff` in `homedeck-knowledge` and `homedeck-telegram`; the zone is
  a setting, the system's by default. Parsing ISO 8601 UTC joins `homedeck_core::time`.
- **Dependencies (D7).** `grammers-client`, `grammers-session`, a direct `tokio`, `jiff`,
  `unicode-normalization`, `toml_edit`; each with its reason in the root `Cargo.toml`. The
  licence list in `deny.toml` is not widened.
- **Telegram session (D8).** Full access to the account. Our own storage over `rusqlite`
  (two SQLite copies in one binary are not acceptable), owner-only permissions that fail
  closed, never logged, exported, packed, collected or copied. `api_hash` lives in the OS
  credential store, `api_id` in the module's settings.
- **Command line (D9).** `homedeck telegram run` collects without a window; a lock on the
  archive keeps it and the desktop apart.
- **Cyrillic in test data (D10).** An exception to the all-English rule: invented Cyrillic
  and Spanish text is allowed in `crates/*/tests/fixtures/`; Rust sources write it as
  `\u{…}` escapes. No real message, name or number, ever.
- **No automatic AI calls (D11).** No schedules and no background summaries.
- **Two modules (D12).** "Telegram" (hue 242) and "Assistant" (hue 262). Ten modules do
  not fit `Alt+1…9`, so the Guide moves to `F1` and stays last on the bar.
- **The ChatImport repository (D13).** Archived on GitHub by the owner, after T5 and a few
  weeks of stable work; never deleted.

Added by the owner the same day:

- **A sandbox without keys.** Both modules can be tried in full before any key exists: a
  demo archive of invented messages and a built-in demo provider that reaches no network.
  The owner enters real provider keys later, in the interface.
- **Publishing.** Each stage is merged into `main` and pushed after a fully green gate,
  without asking again.
- **The reference material** lives in `NEW/` while the work runs and is deleted when it is
  finished; afterwards it is in git history (`e2463be:NEW/`). It is in `.prettierignore`
  until then, since its files are not ours to format.

#### The `grammers` spike (stage T0, 2026-12-11): go

Done without an account and without a connection to Telegram. "Verified" below means
compiled or run offline; everything else was read in the library's sources. The compiling
code (session storage, start-up, gateway, mapper) is in `NEW/grammers-spike/`.

**Decided from it.**

- `grammers-client = "=0.12.0"` with `default-features = false`, and **nothing else of
  grammers declared**: its re-exports (`session`, `sender`, `tl`) are enough. The default
  feature of `grammers-session` brings `libsql`, and a binary with both `libsql` and our
  bundled `rusqlite` does not link on Windows (verified). With the default off there is one
  SQLite, the version already in `Cargo.lock`. The gate should refuse a lock with `libsql`.
- `cargo deny` passes with `deny.toml` unchanged (verified on a copy of the whole
  workspace); three new duplicate-version warnings. 31 packages join the lock. A release
  binary grows by about 3.7 MB.
- Our own `Session` over `rusqlite` works (verified: a round trip across reopening). Owner-only
  permissions must cover the `-wal` and `-shm` files too, and a logout deletes all three.
- Every client type and future is `Send`, and a `current_thread` runtime is enough
  (verified). `api_hash` is needed only to request a code, never to resume a session.
- History, messages by id and downloads use raw requests rather than the library's iterators:
  one request per page, an exact count, `min_id` as a floor, and our own download loop with a
  byte limit. The mapper therefore works on raw messages.

**Corrections to the guide.** The flood threshold is configurable, through the sender pool's
retry policy. Calls take a peer reference, not a peer. A missing id is not `None`: it comes
back as an empty message, which the gateway must turn into `None`.

**Risks the collector must be built against.**

1. The library panics on some paths (two in the sender, several in sign-in, one in dialogs),
   and a panic of the pool ends it. So a supervisor rebuilds pool and client, and sign-in and
   dialog calls are guarded.
2. Live updates are incomplete and the library does not say so: a gap that is too long
   delivers nothing, and a full channel drops updates. Catch-up and the recheck stay the
   source of truth. The update state is saved only when we ask for it.
3. There is no timeout for a connection or a request, and the library's own download loop can
   spin on a revoked session. Every call gets our timeout.
4. A deletion in a basic group or a private chat carries no chat id, only message ids.

The read-only test of I11 is an **allowlist** of request names, not a list of forbidden ones.

**Open until the owner signs in (stage T5, live check).** Nothing below can be learned
without an account:

1. Sign-in: wrong and expired codes, a wrong second password; the session survives a restart;
   exactly one new entry in *Active sessions*.
2. Dialogs: the count against the app; marked ids of a group, a supergroup and a channel;
   how left, restricted and migrated chats look.
3. History: whether the bounds of a page are inclusive, the first and the last page, forum
   topics.
4. Messages by id: what a deleted id, a service message and a foreign id return.
5. Updates: new, edited and deleted messages in every kind of chat; hours offline, then a
   restart.
6. `FLOOD_WAIT`: the real name and value, at a small scale.
7. The session revoked from the app: the error's name, and no hot loop.
8. The network cut: how long until an error, and the reconnection.
9. A chat that became private, or a ban.
10. Media: the byte count, a cancel half-way, a file on another data centre.
11. Read-only in practice: unread counters unchanged, no "read" marks, no online status.
12. Memory with a long dialog list, and the growth of the session file.

Builds on Linux and macOS were not tried; CI will tell.

### 2026-12-16 — Finishing the Telegram and Assistant modules (Q69, owner instruction of 2026-12-15)

The owner asked for the rest of §16 to be finished in one autonomous run — collection,
processing, any model through an API, "everything the guide describes" — then an audit of the
Telegram code (dead code, duplicated logic, magic values), the full gate, a fast-forward merge
into `main` and a push, every other branch and worktree deleted. GitHub CI is out of free
minutes, so the local gate is the check of record for this merge. Decisions taken on the way,
where the guide left room:

- **Dig deeper reopens from the floor**, as ChatImport's `lower_floor` does
  (`max(oldest_done_id, floor_id)`): the earlier Rust version kept `oldest_done_id` and so never
  fetched again what a trim had removed. A chat that never walked its tail starts below its
  oldest stored message.
- **"Hide duplicates" is on by default in `search_messages`**, as Appendix C says; the
  Telegram search slide keeps showing every copy.
- **Packs live in `<archive>/_packs/<id>`** (the `_` keeps them out of every chat walk and
  they move with the archive); a mounted pack can live anywhere the registry points; a pack id
  is a UUID or a short slug and is the only thing ever turned into a path.
- **Note search folds in code** (`search_key`) rather than through `notes_fts`: trigrams do not
  fold accents or "ё", and notes are few. The FTS table is kept in step for later.
- **`save_note_draft` saves nothing and is not offered over MCP** — recorded as invariant I12.
- **The CLI's upkeep (`trim`, `backfill --deeper`, `check --repair`, `export-json`) works
  without connecting**, under the archive lock; the window does the same through the running
  collector when there is one.
- **The import of ChatImport's settings never stores `api_hash` in a file and never reads its
  session**; an existing homedeck library is kept rather than replaced.
- `NEW/` is deleted as planned; the guide and ChatImport's sources stay in git history
  (`git archive e2463be NEW`, see `.ai/project/14-legacy-reference.md`).

Still the owner's: the live checks above and §16.12 of the guide, and the move of §14.5.

### 2026-12-20 — HomeDeck Server: a new track, its layout, and its rule deviations (Q70)

Owner instructions of 2026-12-20, given in the chat:

- **The track.** The owner's specification "HomeDeck Server" (collection, analysis and
  publication from Telegram on a dedicated server) becomes a track of its own outside S0–S14
  and T0–T7: `ROADMAP.md` §17, stages SV0–SV6 (the spec's stages 0–6, in binding order). The
  specification moves into the repository in English as `server/docs/SPEC.md`; the Russian
  original stays out of git.
- **Layout.** `server/` at the repository root is a **separate Cargo workspace** (the root
  manifest excludes it) that reuses homedeck's library crates by path, with the Python
  services in a uv workspace under `server/python/`. Chosen over the spec's `apps/server`
  inside the root workspace, whose network-isolation gate forbids network runtimes there.
- **Code first, build later.** Business logic and basic documentation are written without
  compiling, running or building images (the machine is short of memory; the owner builds and
  fixes later). Tests follow the business logic, aiming at full coverage, also without running.
  Intermediate commits are pushed to the task branch; merging into `main` still waits for a
  green gate.
- **Team.** Implementation by Sonnet 5.5 subagents, every hand-back reviewed strictly by the
  lead; the lead works autonomously, without questions.

Deviations from homedeck's rules for the server, as the spec proposes in its §2.1, taken by the
lead under the instruction to proceed without asking; each is the owner's to reverse:

- **I11 is kept for the collector.** Publishing is a separate bot with its own Bot API token.
- **I1:** cloud models are allowed; a chat marked `local_only` is read only by the local model.
  The rule is a type, not a convention: `server_common::privacy::CheckedAlias` can only be made
  by the check, and the model client takes nothing else. A chat added by invitation link is
  `local_only` by default, and a chat the database does not know yet counts as `local_only`.
- **D8:** `api_hash` comes from a Docker secret; a container has no OS credential store.
- **I12:** the MCP tool `draft_digest` requests a draft; only the owner's button publishes.
- **D11** (no automatic model calls, no schedules) does not apply to the server: scheduled
  digests and enrichment levels 4–5 call models without a button, within the spec's §6.3.
- **Plain HTTP to LiteLLM** inside the Docker network goes through the server's own client
  (`server_common::llm`); `homedeck-ai-api`'s loopback-only rule is not widened.
- `tokio-cron-scheduler` (named by the spec) is replaced by the control API's own scheduler
  over `jiff` and the `schedules` table; `xxhash-rust` (BSL-1.0) by `twox-hash` (MIT).

Still the owner's (spec §13): the digest channel or channels; manual or auto publication at the
start; which chats are `local_only`; which free APIs are acceptable given their data policies;
the time zone (America/Montevideo assumed); the names of the project and the bot; Windows Pro or
Home.

### 2026-12-20 — HomeDeck Server: building allowed, machines, logging (Q71)

Owner instructions of 2026-12-20, given in the chat after the code base was written:

- **Building and running are allowed**: compiling, container images, debugging, experiments.
  This ends Q70's "code first, build later".
- **Machines.** The likely server is an ASUS TUF Gaming F16 FX607VJ (Core 5 210H, 8 cores and
  12 threads, 16 GB in two modules, up to 64 GB; RTX 3050 with 6 GB; one 512 GB NVMe; Wi-Fi;
  Windows 11 Home), not the machine of the specification's §3.1. The system must also run on a
  PC without an NVIDIA card, so the workers adapt to the machine they are on.
- **Cloud model APIs are connected in every case**, so a local model becomes optional.
- **Logging** of every process is a standing goal, introduced step by step, in a form that can
  later be made wider (more processes) and deeper (more detail).

Taken by the lead, the owner's to reverse:

- **A `local_only` chat is still never sent to a cloud model.** On a machine without a local
  model the steps that need one are skipped for such a chat and reported as skipped; "the API is
  always connected" is not read as consent to send private chats to it.

The machine's own state, for stage SV0: WSL is not installed, and 35 GB on `C:` and 13 GB on
`D:` are free on a single disk, while the specification's §3.2 expects 25–40 GB for images alone.

### 2026-12-20 — HomeDeck Server: backups, text, presets, storage, logs, cleanup (Q72)

Owner requirements given in the chat on 2026-12-20, recorded as binding rules in
`server/docs/conventions.md` ("Owner requirements"):

1. Backups of the database and of the logs as zip volumes of at most 4 GB (to send through
   Telegram), cut on logical boundaries, each volume complete on its own.
2. All information kept as text: voice and video notes transcribed, links summarised, other
   non-text content described.
3. 10–15 prompt presets to start, as buttons in the bot, added later without code changes.
4. Free disk space watched, the owner warned below 10 % free; storage paths movable to another
   disk while running, continuing as numbered parts with a record of where each part lives.
5. Logs detailed enough to analyse the project's evolution later, not only its health.
6. Cleanup buttons in the management bot: everything, or chosen parts (database, logs,
   backups, the Telegram archive) in combinations.

What exists on that date: a nightly `pg_dump -Fc` into one file, the newest fourteen kept
(`control-api/src/backup.rs`); the transcriber, linker, vision and enricher services; disk
alerts in the collector and the control API's monitor; the process logging of
`docs/logging.md`. Not built: zip volumes, presets, movable storage with parts, cleanup buttons.

### 2026-12-21 — HomeDeck Server: the data folder

The data folder is `C:\homedeck\data` and the secrets are in `C:\homedeck\secrets`; these are now the
defaults of `setup.ps1` and `compose.yaml` (told to the console session, about 18:20 -03:00). It
replaces the specification's `D:\homedeck-data`. A second disk comes in as a storage part (Q72, item 4).

### 2026-12-20 — HomeDeck Server: run by one person (Q73)

The owner, who builds and runs the system alone, accepted all sixteen of the lead's proposals
in the chat on 2026-12-20; they are binding rules in `server/docs/conventions.md` ("Owner
requirements: run by one person"): a morning self-report, a monthly restore drill, `/menu`,
`hdctl doctor`, a runbook, the session handoff committed in `docs/__arch__/` (English), a
one-command check after an update, container memory limits and a light mode, a spending guard,
ratings of the agent's answers, a weekly evolution report from the logs, a table of what works
without what, retention settings in one place, a version with "what's new", secret reminders,
and an export of knowledge to Markdown. Item 6 changes how sessions hand over: from the next
handoff on, the state file is in the repository, not on the desktop.

---

## Open questions

Status values: **open**, **partly decided**, **deferred**. "Owner" decides every question
unless stated otherwise. A question stays here only while it is genuinely undecided or
unfinished; once it lands it moves to *Closed questions* with one line saying how.

- **Q70** — HomeDeck Server's deviations from homedeck's rules (I1, D8, I12, D11) and the
  spec's §13 questions: **partly decided** (2026-12-20) — the lead applied the spec's
  proposals under the owner's instruction to work autonomously; the owner confirms or reverses
  them, and answers §13.

---

## Closed questions

One line per question; the full reasoning is in the decisions log above, in this file's
git history and in the commits named. Crate names are today's (`homedeck-*`; before
2026-11-29 they were `codepack-*`).

- **Q1** — Auto-update: **closed 2026-11-29, won't do** (owner accepted the
  recommendation). It contradicts I1 and needs its own signing key; the README's
  "Updating" section says to install a new release over the old one (`d07ff6d`).
- **Q2** — Providers and models: **closed 2026-11-29** — Anthropic only, behind
  `AiProvider`; the built-in list is `claude-opus-5-5`, `claude-sonnet-5-5`,
  `claude-haiku-5-5`, each with a 1M-token context, the model field still a free string
  (`ba83c1e`, `9dc77fa`). Local models stay served by the offline handoff. A live
  `homedeck ask` with a real key is an owner step, not an open question.
- **Q3** — Publish the core crates: **closed 2026-11-29, no**; the `cargo publish` deny
  stays.
- **Q4** — A paid version: **closed 2026-11-29, no** — free and open source, `MIT OR
  Apache-2.0` (Q61).
- **Q5** — The name: decided 2026-07-25 as `codepack`; **superseded 2026-11-29** — the
  product is `homedeck` (decision of that date).
- **Q6** — `.homedeck.toml` (formerly `.codepack.toml`, still read): decided 2026-07-25;
  TOML, all fields optional, an unknown key is an error; `homedeck-core::config::project`.
- **Q7** — Classification deduplicated into `homedeck-core::classify`: done (2026-07-25).
- **Q8** — Legacy profiles file ported to `homedeck-core::profiles`: done (2026-07-25).
- **Q9** — `base..target` diff: done (2026-07-25).
- **Q10** — Retention: `Config::history_keep_last_n`, default 50: done (2026-07-25).
- **Q11** — Model limits from a file: done (2026-07-25).
- **Q12** — Localize every artifact: **closed 2026-11-29** — artifacts stay English, the
  interface is localized; the text-dump header and `01_summary.txt` follow the language.
  BLUEPRINT §B.6 notes it (`b8266fc`).
- **Q13** — Cancellation inside each report's loop: not needed, accepted deviation
  (2026-07-25).
- **Q14** — First-Fit Decreasing for splitting: **closed 2026-11-29, won't do** —
  First-Fit-by-group is legacy parity with a deterministic member order.
- **Q15** — AWS secret by context: done (2026-07-25).
- **Q16** — I3 leak with a separator inside the secret: done (2026-07-25).
- **Q17** — One finding per line: **closed 2026-11-29, already held** —
  `collect_secret_hits` returns at most one hit per line, entropy last; the open text was
  stale. A regression test and a corpus line pin it (`2d69090`).
- **Q18** — Short passwords inside URLs: found by position, done (2026-07-27).
- **Q19** — Rendering Mermaid: **closed 2026-11-29, won't do** — the reports keep fenced
  ` ```mermaid ` blocks, which Markdown viewers render; no vendored renderer. BLUEPRINT
  §B.9 notes it (`b8266fc`).
- **Q20** — `file:line` in `REVIEW_CHECKLIST.md`: **done 2026-11-29** — each changed file
  links its first changed line, from `git2` hunks with zero context; `None` for deleted,
  binary and snapshot-only files (`b6de69c`).
- **Q21** — Gate failing on Unix: fixed (2026-09-06).
- **Q22** — The `AGENTS.md` budget: **done 2026-11-29** — the repository map moved to the
  extended-tier `16-repository-map.md`; 29,319 of 30,720 bytes; the limit was not raised
  (`5ad1d79`). The owner's answer also confirmed the earlier demotion of module 15.
- **Q23** — Root-relative ignore entries: done (2026-07-26).
- **Q24** — Sterile copy, Batch 2 languages: **closed 2026-11-29** — no Batch 2 grammars;
  files in those languages are copied unstripped and named as not covered. The checks it
  asked for exist: a destination or archive inside the source is refused, and an
  unparsable file reaches the copy byte-identical (redaction aside) as `FileOutcome::Error`
  (`08a51e9`). The pinned grammar versions in the root `Cargo.toml` are the matrix.
- **Q25** — `scan --fail-on <severity>`: done (2026-08-06).
- **Q26** — `.homedeck-allow` and `schema_version`: **closed 2026-11-29, no bump** — the
  structure is unchanged; filtered findings are counted and named.
- **Q27** — `verify`'s content / generated split: **closed 2026-11-29** — kept; report
  headings unchanged (renaming them would move golden references for nothing).
- **Q28** — `--budget` fuzzy matching: **closed 2026-11-29, accepted** — an ambiguity names
  the candidates; the exact name always works.
- **Q29** — `explain` builds a full plan: **closed 2026-11-29, accepted** — one walk per
  question.
- **Q30** — Sterile copy as one archive: **done 2026-11-29** — `sanitize --archive` refuses
  an existing file unless `--force` (the desktop's save dialog already asks); the
  compression level stays fixed at 6 (`0306b48`). Q32's leftover with it.
- **Q31** — Cancelling inside one file: **done 2026-11-29** — a cancellable reader checks
  the token on every read, for the sterile copy's packer and the export's ZIP and 7z
  writers; a partial archive is removed; RAR kills its child process (`8e3d5d6`,
  `e2e1739`).
- **Q32** — Archive format is a choice, ZIP by default: decided (2026-07-30).
- **Q33** — Screenshots for the README: **done 2026-11-30** — System, Inventory, Disk and
  the Guide, captured from the interface running on its built-in sample data in a headless
  browser (nothing from a real computer, no other window), in `docs/images/` and linked
  from the README.
- **Q34** — Labels in scanner artifacts: **closed 2026-11-29, accepted** — labels reach the
  text dump and git reports only; the README says so (`d07ff6d`).
- **Q35** — The hook passes when the binary is missing: **closed 2026-11-29, kept** — it
  warns and passes; the hard check is the scan in CI.
- **Q36** — `scan --history` 500 commits: **closed 2026-11-29, kept** — the truncation is
  reported; `--max-commits 0` walks everything.
- **Q37** — MCP cancellation: **done 2026-09-05** (`169316a`). A tool call runs on a worker
  thread while the loop keeps reading; `notifications/cancelled` naming that request trips
  its token; MCP resources serve the bundle the export produced. The 2026-11-28
  condensation left it marked open by mistake.
- **Q38** — MCP protocol version `2025-06-18`: **closed 2026-11-29, kept** — revisit only
  if a client refuses it.
- **Q39** — Redacting copied file content: decided no (2026-09-06).
- **Q40** — Absolute paths in artifacts: off by default, done (2026-09-06).
- **Q41** — The API half of `homedeck-ai`: superseded; `homedeck-ai-api` is an ordinary
  workspace member (2026-09-12).
- **Q42** — Settings import/export: done (2026-09-06).
- **Q43** — The copy-time link window: **done 2026-11-29** — the file is opened with
  `O_NOFOLLOW` on Unix and `FILE_FLAG_OPEN_REPARSE_POINT` plus a handle check on Windows,
  with no `unsafe` and no new crate; a swapped *parent* directory is still resolved by the
  OS, as the code says (`101122c`).
- **Q44** — Installer duplicated at the repository root: **superseded 2026-11-29** — no
  binaries in the repository.
- **Q45** — Paths as strings: **closed 2026-11-29, accepted** — non-UTF-8 names and a literal
  `\` are excluded with a visible reason.
- **Q46** — 7z write-only: **superseded 2026-11-29** — 7z and RAR bundles are readable.
- **Q47** — Base ignore list on Linux: decided 2026-09-07; its open point **closed
  2026-11-29, no** — `always_include_dirs` does not reach past base-list pruning.
- **Q48** — Signing: **done 2026-11-29** — `release.yml` writes `SHA256SUMS-<format>.txt.asc`
  when `GPG_PRIVATE_KEY` and `GPG_PASSPHRASE` exist (both or neither); no paid Windows
  certificate or Apple Developer Program, by decision; Authenticode and notarisation steps
  stay secret-gated. The owner creates the key and publishes it as
  `docs/release-signing-key.asc`. Proven only once a tag runs the workflow (`22969cb`).
- **Q49** — Linux log directory form: **closed 2026-11-29, accepted** — BLUEPRINT §D.4's
  exact form, under a test.
- **Q50** — Russian header in `03_text_dump.txt`: done (2026-09-07).
- **Q51** — Parallel copy: **closed 2026-11-29, won't do** — weekly run 46237387786,
  2026-11-29T07:22:17Z: at 50,000 files the copy takes 2.467 s of 9.632 s (25.6%) and
  scales linearly (11.1× for 10× the files).
- **Q52** — Documentation in English: decided (2026-11-28).
- **Q53** — `unsafe` in `homedeck-system`: decided (2026-11-28); its scope beyond
  read-only lists was widened on 2026-11-29 (process actions, the elevation check).
- **Q54** — RAR through RARLAB's tool: decided (2026-11-28); the read-back limit was lifted
  on 2026-11-29. `HOMEDECK_RAR` first, `CODEPACK_RAR` still honoured.
- **Q55** — Single-file export: decided (2026-11-28), extended 2026-11-29.
- **Q56** — Desktop as the default save location: decided (2026-11-28).
- **Q57** — Module system and React frontend: decided (2026-11-28); five modules and
  process control since 2026-11-29.
- **Q58** — Desktop SQLite connection sharing: **closed 2026-11-29, accepted** — one
  connection per command with WAL and `busy_timeout`.
- **Q59** — Desktop glibc on Linux: **done 2026-11-29** — Linux packages are built on
  `ubuntu-22.04` (glibc 2.35); an `objdump` check fails the build above glibc 2.36 and an
  `ldd` check gates the `debian:12` install leg; the Xvfb launch stays soft. Proven only once
  CI runs (`cb2230b`, `22969cb`).
- **Q60** — DMABUF workaround and Linux fonts: **closed 2026-11-29, no code** — the
  workaround is documented in the README; setting it at run time would need `unsafe`. One
  check in a Linux VM (window, fonts, watch mode) is an owner step after release.
- **Q61** — Licence: **done 2026-11-29** — `MIT OR Apache-2.0`, holder `dimbo1324`;
  `LICENSE-MIT`, `LICENSE-APACHE`, every manifest, the README (`3f032a2`).
- **Q62** — Processes left suspended: **done 2026-11-29** — `suspended.json` journal written
  atomically after every suspend/resume/failed rollback; resumed at start through a
  verified target, reused PIDs skipped; `SIGTERM`/`SIGINT`/`SIGHUP` run the exit path;
  lowering a priority records and restores the original (`1a9e50c`, `d0bc0e7`,
  `c598afa`, `d011367`).
- **Q63** — Protected processes: **done 2026-11-29** — desktop-session processes added per
  OS; every process action is refused while homedeck runs elevated, checked in the single
  action gate (`49d363c`, `2ee213f`).
- **Q64** — Clipboard redacted in `full` mode: **closed 2026-11-29, kept** — the copy button
  says so in both languages, and the README (`c51e49a`, `d07ff6d`).
- **Q65** — History key: **done 2026-11-29** — `homedeck_core::history_key` strips `\\?\`;
  lookups accept every spelling, so old rows stay found (`05b340d`).
- **Q66** — Autostart redaction: **done 2026-11-29** — moved into
  `homedeck_security::command_line`, behaviour and tests unchanged (`bffe865`).
- **Q67** — Unverified points of the post-2.2.0 work: **done 2026-11-29** — real 7-Zip 25.01
  fixtures read correctly (`e8ccf43`); the 7z dictionary cap fails closed and is pinned
  against changed renderings (`92fe99e`); the reports flake is gone (`a85272a`); a Maven
  `target` is reclaimable (`7976013`); modules other than Pack load lazily, the entry
  chunk fell from 563 kB to 389 kB (`3a367cd`). A link chosen as the disk-scan root stays
  refused, and per-process network traffic stays unavailable without administrator
  rights — both accepted.

---

An open question does not block work unless a stage touches it. If it does — ask the
owner rather than choosing silently.

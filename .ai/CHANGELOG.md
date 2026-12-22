# Rule Changes Changelog

History of changes to the AI assistant rule system (`.ai/`, `CLAUDE.md`, `AGENTS.md`,
`.claude/`, `.codex/`). Every rule change gets an entry here — see
`universal/08-rules-evolution.md` for the protocol.

Format: date, what changed, why, who decided. Newest first.

## 2026-12-22 — HomeDeck Server has its own repository

**Changed.** `project/10-project-map.md` no longer sends work in `server/` to the server's conventions and
no longer lists `server-handoff.md`; `project/11-commands.md` loses the command `cargo xtask server`,
`project/15-command-reference.md` the section on the server's gate sections, `project/16-repository-map.md`
the description of `server/`. **Why.** The server left this repository, to be rewritten in Go (Q74), and took
its rules along; the checks it needed run in its own gate. No rule for the desktop application or the
command line changed. **Decided by** the owner (2026-12-22).

## 2026-12-21 — the team runs on Claude Opus 5.6 and Claude Sonnet 5.6

**Changed.** `CLAUDE.md` and the five `homedeck-senior-*` agents (`.claude/agents/`, with the same
words in `.codex/`) name Claude Opus 5.6 at effort `high` for the lead and Claude Sonnet 5.6 at effort
`medium` for the implementers. The agents pin `model: claude-sonnet-5-6` instead of the alias `sonnet`.
**Why.** The alias resolved to Sonnet 5.5, so subagents asked for as 5.6 ran on 5.5. **Decided by** the
owner (2026-12-21).

## 2026-12-21 — the server's own rules are reachable from the shared ones

**Changed.** `project/10-project-map.md` says that work in `server/` also obeys
`server/docs/conventions.md` and names `docs/__arch__/server-handoff.md` among the internal
documents; `project/16-repository-map.md` describes `server/` and what to read before working
there. **Why.** The owner's requirements for the server (Q72, Q73) are rules in
`server/docs/conventions.md`, and nothing in `.ai/` led an assistant to them; Q73 also moves the
handoff between sessions from the owner's desktop into the repository. **Decided by** the owner
(2026-12-20, Q72 and Q73; asked again to make future assistants take them into account).

## 2026-12-20 — HomeDeck Server in the gate

**Changed.** `project/11-commands.md` names the command `cargo xtask server [--docker]`, and
`project/15-command-reference.md` describes the two new gate sections, `server rust` and
`server python`. **Why.** The server
is a separate Cargo workspace and a uv workspace (Q70), so the root sections never reached it,
and "the full gate is green" said nothing about it. **Decided by** the owner's instruction of
2026-12-20 to build, test and run the server (Q71); the change adds checks and loosens none.

## 2026-12-16 — the knowledge base in the maps; invariant I12 as a guardrail

**Changed.** `project/16-repository-map.md` says what stage T4 put in `homedeck-knowledge`
(discussions, topics, notes, packs), what `homedeck-chats` and `homedeck-telegram` gained (the
chat selector, "dig deeper", the ChatImport import, console interrupts), and that the Assistant
module has a Knowledge slide. `project/10-project-map.md` lists the new invariant I12 among the
product guardrails. **Why.** The map must name what each crate owns, and a guardrail that the
code enforces belongs where every assistant reads the rules. **Decided by** the owner's Q69 and
the guide's rule that `save_note_draft` saves nothing; recorded during the owner's instruction
of 2026-12-15 to finish the Telegram and Assistant modules. A factual addition; nothing was
loosened.

## 2026-12-15 — `homedeck-assistant` in the repository map

**Changed.** `project/16-repository-map.md` lists the new crate, says what stage T3 added to
`homedeck-ai` and `homedeck-ai-api`, and counts ten desktop modules. **Why.** The map must name
every crate and say where the network is reached: the assistant is offline, a provider comes in
through a trait, and the three crates allowed to reach the network are still three. **Decided
by** the owner's Q69. A factual addition; no rule changed and the network-isolation gate was not
loosened.

## 2026-12-12 — the Telegram module in the repository map

**Changed.** `project/16-repository-map.md` counts nine desktop modules and names the new one.
**Why.** The map had to stay true. **Decided by** the owner's Q69. A factual correction.

## 2026-12-12 — a third network crate, and Telegram is read-only

**Changed.** `project/10-project-map.md` and `project/12-domain-rules.md` name
`homedeck-telegram` beside the two other crates allowed to reach the network, say that
`grammers-*` and `tokio` count as network crates and `libsql` stays out of `Cargo.lock`, and
add the guardrail that Telegram is read-only (I11); `project/16-repository-map.md` lists the
crate. **Why.** The collector (Q69, D2) is the third exception to I1 and the first that runs
in the background; the rules had to name it, and its read-only promise had to be written
where the next agent reads it. **Decided by** the owner, 2026-12-11, in Q69 (D2 and I11).
The network-isolation gate was extended in the same change; nothing was loosened.

## 2026-12-12 — `homedeck-knowledge` in the repository map

**Changed.** `project/16-repository-map.md` lists the new crate. **Why.** The map must name
every crate. **Decided by** the owner's Q69. A factual addition; no rule changed.

## 2026-12-11 — `homedeck-chats` in the repository map

**Changed.** `project/16-repository-map.md` lists the new crate and points at the format
description. **Why.** The map must name every crate. **Decided by** the owner's Q69. A
factual addition; no rule changed.

## 2026-12-11 — ChatImport as the second behavioural reference

**Changed.** `project/14-legacy-reference.md` says where the ChatImport sources are in git
history, how to recover them outside the repository, what to look up in which file, and
which of its defects must not be ported. **Why.** The Telegram and Assistant modules (Q69)
are ported from it, and the files leave the tree when the work ends. **Decided by** the
owner's instruction of 2026-12-11. An addition; no rule loosened.

## 2026-12-10 — the Transcription module has a light variant

**Changed.** `project/16-repository-map.md` describes the module's style as dark and light
instead of the same in either theme. **Why.** The owner asked for a light theme for the
module; the map had to stay true. **Decided by** the owner, 2026-12-10, in conversation.
A factual correction; no rule changed.

## 2026-12-10 — a second network crate, and the Transcription module in the map

**Changed.** `project/10-project-map.md` and `project/12-domain-rules.md` name
`homedeck-transcribe-updates` beside `homedeck-ai-api` as the crates allowed to reach the
network, and forbid giving the transcription engine an option that downloads by itself;
`project/16-repository-map.md` lists `homedeck-transcribe`, `homedeck-transcribe-updates`
and the eighth desktop module. **Why.** The owner asked for the standalone transcription
tool to become a module with engine and model updates from the desktop, and chose a
separate network crate for them (Q68 in `docs/__arch__/open-questions.md`); invariant I1
and the `network isolation` gate step changed with it. **Decided by** the owner,
2026-12-10, in conversation. This widens a guardrail, by that explicit decision.

## 2026-11-30 — commit references follow the published history

**Changed.** The commit that still carried the legacy archive is now referenced by its
published hash in `project/13-progress-tracking.md`, `project/14-legacy-reference.md` and
both `legacy-lookup` skills; `docs/__arch__/open-questions.md` follows the same way.
**Why.** GitHub's push protection rejected the unpublished commits for one fake test key
written as a single literal, so they were rewritten with that literal split, which changed
every later hash. **Decided by** the owner, who asked for a push that would go through; a
factual correction only.

## 2026-11-30 — repository map: the inventory crate and the seven desktop modules

**Changed.** `project/16-repository-map.md` names the Inventory and Guide modules beside
Pack, System, Disk, Environment and Autostart (seven, in `registry.ts` order) and says what
Inventory does. **Why.** The map said five modules and the code has more; a stale map
misleads placement decisions (drift guard in `project/13-progress-tracking.md`). **Decided
by** the tech lead's documentation task; applied by `homedeck-senior-beta`. A factual
correction only, nothing loosened.

## 2026-11-29 — the legacy archive leaves the tree

**Changed.** `docs/__arch__/codepack-main.zip` was removed from the working tree; it stays
in git history, last present at commit `5b531c6`. `project/14-legacy-reference.md` gives
the recovery command; `project/10-project-map.md`, `project/13-progress-tracking.md`,
`CLAUDE.md`, both `legacy-lookup` skills, the stage-planner agents,
`docs/__arch__/README.md`, `ROADMAP.md` and code comments stop naming a file in the tree.
`cargo xtask golden` recovers the archive from history with the `git` CLI itself. Golden
references stay committed, and neither the tests nor CI ever needed the archive.

**Why.** Owner decision 2026-11-29: «Удалить файл … codepack-main.zip и зафиксировать
данное изменение в системе контроля версий Git».

**Decided by** the owner; applied by `homedeck-senior-epsilon`.

## 2026-11-29 — signing paragraph: GPG-signed checksum files (Q48)

**Changed.** `project/15-command-reference.md`'s signing paragraph no longer says Linux
packages are unsigned without qualification: `release.yml` signs each published checksum
file with a detached `.asc` when `GPG_PRIVATE_KEY` and `GPG_PASSPHRASE` both exist. **Why.**
The owner accepted the Q48 recommendation. **Decided by** the owner (2026-11-29).

## 2026-11-29 — repository map names `homedeck-inventory`

**Changed.** `project/16-repository-map.md` lists the new `homedeck-inventory` crate.
**Why.** The map is where a crate's place and the network rule are read; a crate missing
from it is a crate the next session does not know exists. A factual addition, loosening
nothing. **Who decided.** The tech lead's task for the system inventory; `AGENTS.md`
regenerated with `cargo xtask sync-agents`.

## 2026-11-29 — the product is renamed `homedeck`; rules and workspaces follow

**Changed.** Every current reference to `codepack` in `.ai/`, `CLAUDE.md`, `.claude/` and
`.codex/` became `homedeck` (crate, binary, package, environment-variable, MCP-name and
GitHub-URL spellings included). The agent files moved to `.claude/agents/homedeck-*.md`
with their `name:` fields; the `.codex/agents/*.toml` `name` values changed too, so the
mirrors stay name-for-name. `project/15-command-reference.md` states that the old
`CODEPACK_*` variables and `.codepack.toml` / `.codepack-allow` files are still read as a
fallback; `project/10-project-map.md` records "formerly codepack" once. Kept on purpose:
the legacy archive's file name `codepack-main.zip`, and every earlier entry below.
`settings.json` needed no change (no allowlist entry named the product; no deny entry
touched). `AGENTS.md` is not regenerated here: the xtask is renamed in a parallel task,
and the lead regenerates it after merging both.

**Why.** The owner's decision "2026-11-29 — The product is renamed `homedeck`" in
`docs/__arch__/open-questions.md`.

**Decided by** the owner; applied by `homedeck-senior-beta`.

## 2026-11-29 — real-window E2E tests documented

**Changed.** `project/15-command-reference.md` gains a "Real-window E2E tests" section:
the `e2e-real-window` script, the drivers each platform needs, the `custom-protocol`
build trap, the single-instance refusal, the throwaway profile, and why no project is
opened. Extended tier only; `AGENTS.md` regenerated.

**Why.** A new routine job and a non-obvious build trap (a plain release build loads the
dev-server URL).

**Decided by** the owner's task (HANDOFF §5 item 1); wording by the implementing agent.

## 2026-11-29 — repository map to an extended module; rules for process control and packaging

**Changed.**

- New `project/16-repository-map.md`, extended tier (the compiled `AGENTS.md` carries only
  its pointer). The crate list and "Other areas" moved there from `10-project-map.md`,
  which keeps one line pointing to it, and were brought up to date: `codepack-disk`,
  `codepack-environment`, the guarded process actions and volumes and autostart in
  `codepack-system`, the five desktop modules, readable `.7z`/`.rar` bundles.
  `CLAUDE.md` imports it.
- `project/12-domain-rules.md`: the System module is no longer read-only — process actions
  go only through `VerifiedTarget`, with the refusal classes named.
- `project/15-command-reference.md`: the packaging paragraph now covers the macOS `.dmg`,
  `CODEPACK_TAURI_CONFIG`, the signing secrets `release.yml` reads, and that
  `setup.exe`/`SETUP.txt` are untracked local files; the "macOS bundle stays in S14" claim
  is gone.

**Why.** `AGENTS.md` stood at 30,648 of 30,720 bytes and the limit must not be raised;
the repository map is lookup material. Several facts no longer matched the code.

**Decided by** the owner, 2026-11-29: «Принять все (рекомендую)» — accepting Q22's
recommendation, and confirming the earlier demotion of `15-command-reference.md`.

## 2026-11-28 — every document in English; `codepack-system` may use `unsafe`

**Changed.**

- `project/10-project-map.md`: the language policy now says every file in the repository
  is English, internal documents included; owner reports in chat stay Russian. The
  internal/external audience split stays, with `CHANGELOG.md` listed as external and the
  linking rule stated once: `README.md` links every external document and no internal
  one. The repository map gains `codepack-sanitize`, `codepack-system`, the two S13
  crates, and the React frontend.
- `project/13-progress-tracking.md`: a `**Status.**` line in `ROADMAP.md` is written in
  English; a new internal document is English too.
- `project/12-domain-rules.md`: the `unsafe` rule names its one approved exception —
  `codepack-system`'s FFI modules, each block with a `// SAFETY:` comment — and the
  network rule notes that `codepack-system` lists sockets but never opens one.
- `project/11-commands.md`, `project/15-command-reference.md`: the frontend gate includes
  the vitest suite; `pnpm --filter @codepack/ui test`; the frontend stack; where RAR
  output comes from and how the `rar` tool is found.
- Mirrors: `codepack-repo-maintainer` and `codepack-desktop-ui` (`.claude/agents/`,
  `.codex/agents/`), `project-maintenance` and `stage-episode` (both skill trees);
  `.codex/config.toml` comments translated. The earlier Russian entries of this
  changelog are translated.

**Why.** Owner instruction 2026-11-28: "Remove redundant documentation. Make all
documentation current for the project. All documentation must be in English." This
reverses the 2026-07-30 rule that internal documents are Russian. The `unsafe` exception
follows the owner's 2026-11-28 decision to build the System module over Rust's low-level
OS interfaces (`docs/__arch__/open-questions.md`, Q53). Both decisions reached this task
through the team lead's instructions, not through a direct owner message in the session
that made the edit.

**Effect.** No guardrail is loosened except the named `unsafe` exception, scoped to one
crate's FFI modules. `AGENTS.md` regenerated at 29.9 KiB of 30 KiB; the additions were
paid for by tightening `10-project-map.md`.

**Decided by.** Owner, 2026-11-28 (relayed by the team lead).

---

## 2026-09-12 — S13 finished, so I1's exception is real again

**Changed.** `project/10-project-map.md` and `project/12-domain-rules.md` restate the
network rule: `codepack-ai-api` may reach the network, only the two front ends may depend
on it, and only on an explicit user action. `project/15-command-reference.md` records that
`cargo xtask ai-api` and `ai-api-weekly.yml` are gone. `AGENTS.md` regenerated.

**Why.** Finishing stage S13 required a workspace member to depend on the crate carrying
the HTTP client, which the `network isolation` gate step refused by design. The modules
said "no exception since Q41", which stopped being true the moment the owner decided the
API path should ship.

**Effect.** The rules describe the mechanism as it now is: one named crate with a client,
one named pair of crates allowed to reach it. The second half is new and is the stricter
part — it keeps a transport from sitting under the export pipeline, where no user action
would gate it. Adding a name to the permitted list is an owner decision, not a build fix.

**Note on the budget.** `AGENTS.md` came out at 30.0 KiB with 32 bytes of headroom under
the hard limit. Q22 has warned about this since July; the next module edit will very
likely have to shrink something or mark a module `tier: extended` first.

**Decided by.** Owner, 2026-09-12 (recorded in `docs/__arch__/open-questions.md`).

---

---

### 2026-09-08 — `#[cfg(unix)]` is not one filesystem

**What changed.** `15-command-reference.md`'s Platform notes gain a bullet: a test that
writes a genuinely non-UTF-8-named file to disk needs `#[cfg(target_os = "linux")]`, not
`#[cfg(unix)]` — Linux stores a filename as an opaque byte string, but macOS's APFS
validates it as UTF-8 and refuses to create the file at all.

**Why.** During the 2026-09-07 audit remediation, pushing to CI for the first time in
that pass turned up a macOS gate failure:
`codepack-scanner::plan::build::tests::a_real_non_utf8_named_file_on_disk_does_not_break_the_whole_plan`
panicked with `Os { code: 92, ..., message: "Illegal byte sequence" }` — not in the code
under test, but in the test's own fixture setup (`fs::write` with a `\xC0\xC1`-named
path), because macOS's filesystem rejects the name outright. The existing "write the
platform-independent check" bullet already covered *behavior*; this is the same
principle applied to *test fixtures that touch a real filesystem*, which is a distinct
enough failure mode to name concretely so the next agent recognizes it on sight rather
than re-diagnosing it. Fixed by narrowing the `#[cfg]` to Linux; the classification
logic itself was already separately proven platform-independent by a synthetic-path
unit test beside it that builds a `WalkedFile` in memory and never touches a
filesystem, so no coverage was lost.

**Who decided.** Discovered and fixed autonomously (a concrete example of an existing
rule, not a new constraint) while finishing the 2026-09-07 audit remediation task.

### 2026-09-07 — A checked-but-not-enforced boundary, and a check tested one-sided

**What changed.** `04-architecture-boundaries.md` gains a rule under "Boundaries": a
value that must be checked before use needs a type only the check can construct (a
newtype with a private field and a validating constructor) or a gate step no caller can
route around — a doc comment telling callers to check first is not an enforced boundary.
`06-quality-and-testing.md` gains a matching rule under "Tests": a check with two
outcomes needs a test for each outcome, because a suite that only feeds a check inputs
it should reject cannot distinguish a correct check from one that rejects everything.

**Why.** The 2026-09-07 audit's two critical desktop-app findings were both this exact
shape. Five of six bundle-opening commands validated a result path only by convention —
each was supposed to call the one command that checked it, and one had simply forgotten
to — so the check was bypassable by omission, not by any hostile input. The check itself,
once found and reached, turned out to reject every path unconditionally (a `LIMIT 0` SQL
query that SQLite defines as "zero rows", mistaken for "no limit"), and no test caught
it because every existing test fed it a path that was supposed to be rejected anyway; a
check that always fails passes every one of them identically to a correct check. Both
defects reached the point of a security audit rather than a code review because nothing
in the rules named either shape as a thing to watch for.

**Who decided.** Assistant, under `08-rules-evolution.md`: a review (the audit) found the
same class of defect twice in one codebase, which is the rule's own trigger for adding
guidance rather than only fixing the instances.

---

### 2026-09-06 — Q21 has a name, and the platform notes stop hedging

**What changed.** `11-commands.md` now states plainly that CI runs all three OS legs
independently, and points at `15-command-reference.md` for how to read a red one — a new
section there explaining that a step's log needs admin rights on the repository while a
workflow annotation does not, which is why the gate annotates the failing section and
every failing test by name. The platform note stops calling Windows the target and stops
describing `TODO(cross-platform)` code that no longer exists; it gains one rule instead:
write the platform-independent check, not the one your own machine agrees with.

**Why.** Q21 — "the Unix gate fails, cause unknown" — had been open since July because the
failure was unreadable from outside, not because it was hard. Once the annotations were
added it took one run to name it: a single traversal test, failing on both Unix runners
because `Path::components` splits on a backslash only on Windows. A rule module that still
described the switched-off state would have sent the next session looking for markers that
are gone.

**Who decided.** Assistant, under `08-rules-evolution.md`: correcting a factually false
module and recording a constraint the owner's 2026-09-06 cross-platform decision implies.

### 2026-09-06 — no workspace crate reaches the network, and cross-platform is back

**What changed.** `12-domain-rules.md` and `10-project-map.md` both said network access was
forbidden "except the stage S13 integration". S13's API path now lives in
`codepack-ai-api`, which `workspace.exclude` keeps out of the product, so the rule is
absolute inside the workspace and both statements say so. `15-command-reference.md` gains
`cargo xtask ai-api` — the command that formats, lints and tests that excluded crate — and
its platform note no longer presents Windows-only as settled.

**Why.** Two owner decisions of 2026-09-06 (Q41, and the reversal of the 2026-07-26
Windows-only scope). The rule modules described a state that no longer exists, and a rule
that is factually false is the case `08-rules-evolution.md` names as a mandatory
correction.

**Who decided.** Owner, 2026-09-06. The wording is the assistant's; the constraints are
the owner's.

### 2026-09-06 — a report reaches raw content only through a read that says so

**What changed.** `12-domain-rules.md` gains a rule: raw project file content is available
to a report only through `codepack_reports::text::read_text_unredacted`, and every report
that calls it must be listed with a justification in
`crates/xtask/src/report_redaction.rs`, checked by the new `report redaction` step of
`cargo xtask gate`. `11-commands.md`'s gate policy now names that step beside
`network isolation`.

**Why.** The previous wording — every report that quotes file content must call
`redact_line` first — had already been broken: three reports wrote `package.json` scripts
into artifacts unredacted (2026-09-05 audit, finding No. 2). A violation of that rule
looks exactly like an ordinary `push_str(&format!(...))`, so review does not catch it, and
of the reports that read files only a third called the redactor. A rule that cannot hold
by memory becomes a check the build performs — which is what was already done for I1.

**Who decided.** Claude, while working the 2026-09-05 audit (findings No. 2 and No. 20).
Within the "may change autonomously" scope of `08-rules-evolution.md`: it adds a
constraint and removes none.

### 2026-08-05 — a date is never taken without its moment

**What changed.** New universal module `09-time-and-timestamps.md`: any fact carrying a
date is read and reported at full precision — hours, minutes, seconds, and the zone —
and the git commands the rules prescribe now say so. The orientation ritual in
`13-progress-tracking.md` and the coordination check in `07-multi-assistant.md` both
moved from `git log --oneline` to
`git log --date=iso-strict --pretty=format:"%h %cd %s"`; the `stage-episode` skill and
the stage-planner agent were updated on both the `.claude/` and `.codex/` sides. The
module is marked `tier: extended`, so `AGENTS.md` carries its essence line rather than
its full text — the compiled file was 30127 of its 30720-byte budget before this change,
and the essence line states the rule completely.

**Why.** Owner instruction: a date with no time cannot order two things that happened on
the same day, and several commits a day is this project's normal rhythm. The same
instruction reached the product — `codepack-core::time` no longer offers a date-only
formatter, and the Git sections of `04_git_report.txt`, `05_git_deep.txt` and
`21_git_timeline_report.md` stamp every commit to the second.

**Who decided.** Owner, 2026-08-05.

### 2026-07-30 — internal vs external documents

**What changed.** `BLUEPRINT.md`, `ROADMAP.md` and `docs/decisions/open-questions.md`
moved into `docs/__arch__/` and are now labelled *internal*: Russian, for whoever builds
this, never linked from anything a user reads. `README.md`,
`docs/architecture/overview.md` and `docs/architecture/invariants.md` are *external*:
English, with `README.md` as the hub every other external document hangs off.
`10-project-map.md` gained the split and a rewritten language policy;
`13-progress-tracking.md` gained the duty to keep `README.md` current and to decide a new
document's audience before its location.

**Why.** Owner decision. The two audiences were mixed: a stage plan and a product
specification sat beside the file a first-time user opens, and the external documents
were in a language a general audience cannot read.

**Who decided.** Owner, 2026-07-30.

### 2026-07-27 — `doctor` checks git settings, `clean-project` explains a refusal

**What.** `11-commands.md`: two factual clarifications. `clean-project` now names the
cause when `git status` cannot see the whole tree (on Windows almost always
`git config core.longpaths true`), and `doctor` checks `core.hooksPath` and
`core.longpaths`, not only that tools are present.

**Why.** The owner got a `clean-project` refusal with no hint of what to fix: an unset
`core.longpaths` plus pnpm's deep nesting exceeding the 260-character path limit.
Separately, `doctor` reported a false "all good" for git hooks: it checked that the
tracked `.githooks/pre-commit` exists (always true), not that git points at it.

**Effect.** The module describes what the scripts actually do. Both are factual
corrections, not a loosening.

**Decided by.** Agent, autonomously (factual corrections are allowed by
`universal/08-rules-evolution.md`), after the `fix/dev-scripts-hardening` task.

---

### 2026-07-26 — Script orchestrator, and the commands module split for the Codex budget

**What.** A cross-platform Python script orchestrator: a thin root entry point
`dev_tools_scripts_runner.py` and all logic in `scripts/` (`runner/`, one directory per
script, shared `_toolkit/`). Eight scripts: `quality-gate` (default), `format-code`,
`dev-run`, `build-installer`, `doctor`, `install-hooks`, `clean-project`, `selftest`.
`11-commands.md` gained "The script orchestrator — start here" and the **standing duty**
to keep the scripts accurate and cross-platform in the same task that changes the
workflow. `10-project-map.md` records `scripts/` and the root entry point; `CLAUDE.md`
points at the orchestrator. The reference part of `11-commands.md` (per-layer commands,
the Tauri working-directory trap, platform notes) moved to the new
`15-command-reference.md`, marked `<!-- tier: extended -->`. Mirrors updated:
`project-maintenance` and `stage-episode` on both sides.

**Why.** Owner requirement 2026-07-26: one fast, uniform, cross-platform door to routine
jobs for people and agents, easy to extend, with no cross-script dependencies and no
hard-coded parameters. The split was forced by the `AGENTS.md` budget (30 KiB, under
Codex's 32 KiB ceiling): raising the limit would have made the file larger than Codex
reads, hiding rules silently.

**Effect.** Routine jobs run the same way on every OS; genuinely Windows-only scripts
refuse with a reason. Claude still sees every rule in full; Codex sees the reference
module as one Essence line. Q22 moved from "the next addition breaks the limit" to "a
repeatable mechanism exists", but stays open while headroom is thin.

**Decided by.** Owner — the orchestrator and its requirements. The module split is a
technical consequence chosen by the assistant; demoting a tier drops content from the
compiled entry point and needs owner approval, which was recorded in a previous session's
transcript rather than in a live owner message, so Q22 stays open until confirmed.

---

### 2026-07-26 — Windows-only, formatting, installer: commands and project-map modules

**What.** `11-commands.md`: platform notes rewritten for the single supported platform
(Windows 10/11), noting that disabled cross-platform code is marked
`TODO(cross-platform)` rather than deleted; `cargo xtask install-hooks` and
`cargo xtask package` added; a "Formatting" section (rustfmt + Prettier, a pre-commit
hook via `core.hooksPath`); the gate policy gained frontend checks and "in CI they fail
rather than skip"; the dev command fixed to `pnpm desktop:dev` instead of
`pnpm --filter @codepack/ui exec tauri dev`, which never worked. `10-project-map.md`:
the desktop binary name corrected to `codepack-desktop`. Mirrors
`.claude/agents/codepack-desktop-ui.md` and `.codex/agents/desktop-ui.toml`:
`cargo tauri dev` → `pnpm desktop:dev`.

**Why.** The owner's 2026-07-26 decision narrowed the build to Windows and required
auto-formatting and an installer. Three facts in the modules were simply false: the
`tauri dev` command, the binary name, and the claim that frontend checks ran in CI (the
workflow had neither Node nor pnpm, so they skipped silently).

**Decided by.** Owner — the narrowing, formatting, installer. The false facts and the
missing changelog entry were found by independent review (`codepack-quality-reviewer`).
(The Windows-only narrowing was reversed on 2026-09-06.)

### 2026-07-25 — `cargo xtask golden` added to the commands module

**What.** `11-commands.md` gained `cargo xtask golden` and a note that it is a
developer-machine command: it needs Python, CI never runs it, and regenerating references
to make a test green is forbidden.

**Why.** The command arrived with golden parity (`docs/__arch__/ROADMAP.md` §8), but the
rules did not know it. `sync-agents --check` cannot catch such a gap by construction — it
checks that `AGENTS.md` matches the modules, not that the modules are complete. Same
precedent as `cargo xtask deny` on 2026-07-22.

**Decided by.** Found by independent review of the core-hardening task.


## 2026-07-22 — `cargo xtask deny` documented

**Changed.** `.ai/project/11-commands.md` now lists `cargo xtask deny` and notes that
`cargo-deny` is a separately-installed binary, not a `rust-toolchain.toml` component.

**Why.** Stage S1 wired `cargo deny check` into `cargo xtask gate` now that the
workspace has real dependencies (`deny.toml`'s own stated trigger condition).

**Effect.** Contributors and CI both need `cargo-deny` on `PATH` for the gate to pass;
`cargo xtask doctor` reports its presence.

**Decided by.** Owner (S1 task).

---

## 2026-07-22 — Sync tooling moved to `cargo xtask`; two modules marked `extended`

**Changed.** `dev_tools_scripts_runner.py` and `scripts/dev_tools/sync_agents_md.py`
removed; `cargo xtask sync-agents` (already implemented) is now the only way to
regenerate `AGENTS.md`. References in `.ai/README.md` and `.claude/settings.json`
updated. `universal/08-rules-evolution.md` and `project/14-legacy-reference.md` marked
`<!-- tier: extended -->` with an `> **Essence.**` line each.

**Why.** Stage S0 (`docs/__arch__/ROADMAP.md` §2) requires the temporary Python sync script to be
retired in favor of `cargo xtask`. Separately, module growth since the previous entry
pushed the assembled `AGENTS.md` to 31.7 KiB, over the 30 KiB budget — `sync-agents
--check` was failing.

**Effect.** `cargo xtask sync-agents --check` passes again (25.7 KiB). Rules-evolution
and legacy-reference are situational (read when a task actually touches them), so they
compress well; `CLAUDE.md` still imports them in full for Claude Code regardless of tier.

**Decided by.** Agent, within the autonomous-fix scope of `08-rules-evolution.md`
(correcting a stale reference and restoring a budget invariant, not loosening a rule).

---

## 2026-07-22 — Rule system switched to English

**Changed.** All agent-facing configuration translated from Russian to English:
`.ai/` modules, `CLAUDE.md`, `.claude/` and `.codex/` workspaces, the sync script,
and the generated `AGENTS.md`. Essence markers renamed from the Russian word to
`**Essence.**`.

**Why.** Owner decision. English is the working language of the toolchain and keeps the
compiled entry point roughly half the byte size, which removes the pressure on the
32 KiB Codex instruction budget.

**Effect.** All modules returned to `inline` tier; the `extended` tier mechanism is
retained for future growth but currently unused. Language policy recorded in
`project/10-project-map.md`.

**Decided by.** Owner.

---

## 2026-07-22 — Rules evolution module added

**Changed.** New module `universal/08-rules-evolution.md` plus this changelog.

**Why.** Owner asked for the rule set to evolve during the project so agents always work
from current instructions. Without a defined protocol, rules drift out of sync with the
code and agents silently follow stale guidance.

**Effect.** Rule changes now have mandatory triggers, an autonomous-versus-approval
split, a fixed procedure, a review cadence, and a retirement path. The prime safeguard
forbids weakening a rule to make the current task pass.

**Decided by.** Owner.

---

## 2026-07-22 — Rule system created

**Changed.** Initial rule system: seven universal modules (workflow, checklist, scope
and style, architecture boundaries, security, quality, multi-assistant), five project
modules (project map, commands, domain rules, progress tracking, legacy reference),
`CLAUDE.md` entry point, generated `AGENTS.md`, mirrored `.claude/` and `.codex/`
workspaces with eight agents and five skills.

**Why.** The project is rewritten on Rust + Tauri almost entirely by AI agents. Agents
lose context between sessions, so the operating knowledge must live in files with a
defined orientation ritual.

**Effect.** Any agent in any session can locate the project state from files alone.

**Decided by.** Owner.

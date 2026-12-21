# HomeDeck Server — state and handoff

The state of `server/` between sessions (owner decision Q73, item 6). Every session reads it
first and leaves it true at its end; history is in git, so nothing here is a log. The plan is
`ROADMAP.md` §17, the decisions are `open-questions.md`, the current task is
`task-checklist.md`.

> **You are another assistant continuing this work? Start here.** In this order: read this file
> to the end; `server/docs/conventions.md` (above all the owner's requirements Q72 and Q73);
> `task-checklist.md`; then `git log -15 --date=iso-strict --format="%h %cd %s"` on `main` and on
> `feat/server-next`. **Mode now: code only** (instruction 11): write business logic first, then
> tests, then deployment, then documents, and run nothing: no compiler, no tests, no containers.
> The owner debugs it themselves; ask them before building anything. Work on
> `feat/server-next` or a branch from it, commit small, end the subject with `[skip ci]`, say
> `(unbuilt)` in it, never push to `main` without the owner's word. Take the next item of "What is
> left to write" below, and leave this file true when you stop.

**State as of 2026-12-21T17:40-03:00 (one subagent is writing the Markdown export).** `main` (`68cd53c`) holds two kinds of code; newer, unbuilt
work is on `feat/server-next` and on the part branches listed under "Where things are":

- **Built and proven**, up to commit `2eb55ef`: the full gate was green (13 sections). The stack
  then ran for the first time on the owner's PC (profile `cpu`): migrations, an invented chat
  indexed and found in three languages, its link read by the linker under the same trace,
  `hdctl status`, a backup, a log level changed while running; eight containers in 320 MB. The
  deployment fixes after it were tried on that stack. The bot's `/menu` and prompt presets came
  later and passed the Python checks (945 tests of the bot).
- **Not built as a whole**: the backups in volumes, see "Unbuilt". The gate has not run since
  `2eb55ef`.

Never started yet: collector and bot (no keys), agent and LiteLLM (no model key), enricher (its
model is not downloaded), transcriber (no speech models), the ops profile.

## Where things are

- The code is `server/`: its own Cargo workspace, and a uv workspace in `server/python`.
- `main`: what the owner merged. `feat/server-next`: the integration branch of the unbuilt work,
  checked out in `.claude/worktrees/homedeck-server-patches-4ac589`.
- One part branch is open: `feat/next-upkeep`, in `.claude/worktrees/next-upkeep` (the Markdown export
  and its doors, `docs/degradation.md`, a few missing lines of `logging.md` and the runbook). All the
  others (`next-report-tests`, `next-doctor`, `next-answers`, `next-storage`, `next-contracts`) are
  merged and their worktrees removed. `git log feat/server-next..feat/next-upkeep` says what is not
  merged yet. Migrations 0005 to 0010 are all in use; the next number is 0011. **Three subagents at
  once** (owner, 2026-12-21, evening): they share the usage limit.
- Rules: `server/docs/conventions.md` (with the owner's requirements Q72 and Q73),
  `server/docs/logging.md`, `server/docs/architecture.md`; the specification is
  `server/docs/SPEC.md`.

## Owner instructions in force

1. Building, container images, running and experiments are allowed (Q71).
2. Logging of every process is a standing goal, wider and deeper step by step.
3. The likely server is an ASUS TUF Gaming F16 FX607VJ (Core 5 210H, 16 GB, RTX 3050 6 GB, one
   512 GB NVMe, Windows 11 Home without WSL; 35 GB free on `C:` and 13 GB on `D:`), and the same
   code runs on a PC without an NVIDIA card.
4. Cloud model APIs are always connected. A `local_only` chat never reaches a cloud model:
   without a local model its steps are skipped and reported as skipped (the lead's reading, the
   owner's to reverse).
5. The lead runs on Claude Opus 5.6 at effort `high`, three subagents on Claude Sonnet 5.6 at effort
   `medium` (owner, 2026-12-21). The app reads the agents' definitions from the main checkout when a
   session starts, and its alias `sonnet` means Sonnet 5.5: until the definitions that pin
   `claude-sonnet-5-6` (on `feat/server-next`) are in `main`, subagents run on 5.5. Every delivery is strictly reviewed; work
   autonomously.
6. Touch nothing of Telegram on this machine; stop no process that is not ours.
7. Reports to the owner are Russian, files are English.
8. `main` takes a merge on the owner's explicit word. The rule is a green `cargo xtask gate` first;
   on 2026-12-21 the owner asked for the merge without it, so the next build starts with the gate.
9. Near the end of the 5-hour usage limit, bring the work to a logical end, update this file,
   and leave on the owner's desktop only a short Russian pointer to it.
10. The requirements of Q72 and Q73 bind every task.
11. **Code only, until the owner says otherwise (2026-12-21).** They need the laptop: no builds,
    no `cargo check`, clippy or tests, no `uv sync`, pytest or pyright, no containers. Only
    reading, writing, formatting (`cargo fmt`, `ruff format`) and committing. The owner builds
    and runs it later, alone or with a session. So:
    - every commit of unbuilt code says so in its message;
    - what to build and check, and where to look first, is listed below under "Unbuilt".

## Unbuilt: the backups in volumes (`a84d5db`)

`control-api/src/backup/`, `hdctl backup list|check`, the monthly `backup_check` job, the log
archive, `server/docs/backups.md`. Compiled before the last edits, and 55 unit tests of the
control API passed; of its Docker tests at least eight passed and the run was stopped when the
owner needed the laptop. Never run: clippy, `cargo deny` with the new `zip` dependency, the new
tests of hdctl, server-common and server-db, the Python edits (`api.py`, `test_clients.py`), and
the Docker tests of the log archive and of a cancelled backup.

When building resumes: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D
warnings`, `cargo test --workspace`, the Docker tests, the Python checks, `cargo xtask gate`.
Look first at:

1. `backup/check.rs`, `check/throwaway.rs`: restoring the schema piece (extensions, comments).
2. `backup/snapshot.rs`, `copy_blocks`: a range that comes out too large drops the COPY stream and
   halves the range; no test forces that path.
3. `backup/logs.rs`: Docker's log frames re-split across chunks, the watermark in whole seconds.
4. `backup/pack.rs`: the size budget (property tests ran once).
5. The free-space check adds up table data, so it may refuse a backup that would fit.

Left: a backup button in the bot's `/menu` (the walk test asks for it once the command exists), a
real `manifest.json` example in the document, the old single `.dump` files (neither counted nor
pruned now), large objects (not backed up, and not used).

## Unbuilt: `feat/server-next`

Written on 2026-12-21 without a compiler, read by the lead only in part. Never built, never run.

**Cleanup by the owner** (complete, with tests): `control-api/src/cleanup/`, `api/cleanup.rs`, the
collector's `wipe_archive` command (`services/collector/src/wipe.rs`, `Host::while_stopped`),
`hdctl cleanup`, the bot's `/cleanup` and `/backup`. A run: a plan and a ten-minute token bound to
the person and the targets; the phrase «УДАЛИТЬ ВСЁ» when everything goes; then archive, database,
backups, logs, exports in that order, audited before and after. When the archive goes and the
database stays, `archive_progress` and `archive_state` are emptied and `messages.archive_part` is
set to NULL, because the indexer would otherwise take the first new part for a trim and delete the
old messages from the search. Look first at: `Host::while_stopped` (a command still holding the
collector makes the wipe answer `busy`); the SQL of `cleanup/database.rs`; `stream.purge()` on
async-nats 0.53; `CleanupCb`'s packed form in the bot's tests. Missing: a test over the sources
that neither the agent nor `server-tools` can reach a cleanup.

**Reports and the disk watch** (the Rust half): migration
`0005_process_figures_and_reports.sql`; `control-api/src/reports/` (figures gathered while the logs
are archived, written in one transaction with the log watermark; morning; weekly; disk watch every
ten minutes with hysteresis); `api/reports.rs`; `GET /v1/reports/morning|weekly?fresh=true`; two
built-in schedules; `[storage] warn_free_percent` and `critical_free_percent`. Delivery is an
alert with the code `report_morning` or `report_weekly`: the bot must fetch the report from the API
and must not collapse such an alert. Look first at: the upsert with `unnest … WITH ORDINALITY` in
`reports/store.rs`, the weekly SQL casts, `observe()`'s type inference around `ReportError`.
Built, unrun: the Python mirror (`api.py`, `clients.py`); the bot (`/report`, the menu item,
`report_views.py`, the `report_*` codes in `consumers.py`, the fakes in `test_bot_dispatcher.py`).
Built, unrun: `hdctl report morning|weekly [--fresh]` (`commands/report.rs`).
The doors: `homedeck_bot/report_views.py`, `/report` and its menu item, the two alert
codes in `consumers.py`, `hdctl report`, the Python mirror; the lead compared every code and growth
subject of the server with the bot's texts, they match. Also look at: `commands/report.rs`
(names re-exported from `api.rs` may clash), five lines over 100 columns in `report_views.py`
(`ruff format` settles them). Missing: **every test of the reports** (figures, hysteresis,
percentiles, morning, weekly, rendering, `hdctl`; the `mod tests;` lines come with the files;
`schedules/tests.rs` must expect two more default jobs), `logging.md` (what is kept of a line),
the runbook's disk section, `contracts/http/`.

The control API's unit tests of all this are written and merged; they are complete.

**Ratings of answers** (complete, with tests): migration `0006_answer_ratings.sql` (an id, the
alias and "from the cache" on `agent_turns`; one row per rated answer), `POST
/v1/answers/{id}/rating`, `agent/ratings.rs`, the bot's thumbs, `hdctl rate`, the weekly
report's `ratings`. Look first at `ADD COLUMN id bigserial UNIQUE` with the foreign key on it, and
clap's `#[value(name = "none")]`.

**`hdctl doctor` and `hdctl check`** (complete, with tests): `cli/hdctl/src/doctor/`, `check/`,
`server_common::selfcheck`, `POST /v1/selfcheck/purge` (the chat's id is a constant of the server). The
check writes into the archive folder on the host: once storage in parts is merged it must write into
the **active** part. Look first at `doctor/services.rs`, `check/steps.rs`, the tests that script polling
with `up_to_n_times`.

**The spending guard** (complete, with tests): `[spending]` (nothing is paid until the owner lists
`paid_aliases`), migration `0007_model_spending.sql`, `server_common::spending`,
`homedeck_common/spending.py`, the control API's `spending/`, `/spending`, `hdctl spending`. A refused
`smart` call goes to the local twin, or to `small` where no local model runs. Unproven: LiteLLM's reply
header `x-litellm-attempted-fallbacks`; without it only a 429 or a 5xx counts as the chain running out.

**Storage in parts** (complete but for the Linux tablespace, with tests; `docs/storage-parts.md`, "As
built"): `server_common::storage`, the collector's `switch.rs`, the indexer's `parts.rs` and
`engine/sync.rs`, `waiting.rs` in the transcriber and vision, the control API's `storage/`, migration
`0009_storage_parts.sql`, `hdctl storage list|switch|join`, the bot's `/storage`, `deploy/storage.ps1`
(parsed, never run). Rules that hold it together: an offline part or an unreadable registry never
causes a deletion; the newest part owns a message (in SQL, whatever the order of reading); after a trim
the months are read again from the older parts; part 1 cannot be detached, because the settings and the
registry are on its disk. Look first at: `collector/src/switch/tests.rs` (a crash at every write),
`indexer/src/it/parts.rs`, the `WHERE` of the two upserts, `startup.rs`, `hdctl`'s `storage/join.rs`. No
test runs the whole switch of the control API against a collector.

**Upkeep** (complete but for the export): `mem_limit` for every container and `deploy/machines/light.env`;
`[retention]` with a daily job, and `hd_rebuild_aux` in `0008_upkeep.sql`, so a removed transcript leaves
the search too; the version (`server_common::version`), `server/CHANGELOG.md` and the bot's "what's new"
(`release_notes.py`); `[secrets]` and the daily `secrets_check`. Look first at `secret_watch/litellm.rs`:
the field names of LiteLLM's `GET /health` were never seen on a running LiteLLM, and with other names it
would report nothing.

**Contract gaps** (complete, with tests): the sign-in steps now leave the collector in the words the
bot and `hdctl` wait for (`code_sent`, `password_needed`, `signed_in`, `failed`; before this they
were `need_code`, …, so no sign-in could have finished), with `wait_seconds`; `CheckIssueWire.repaired`;
`DigestModeUpdate` and `SettingsPatch.confirm`; `SearchHit.link_public`; pictures in Python's
`ChatMessage`; the reason of `deferred` media; `DigestView.title`, and an edit that drops the heading
keeps the stored one; `digests.job_id` (migration 0010), so a job delivered again, or retried after a
failure, goes on with its own row; CrispASR pinned to `v0.8.61`. Look first at `ON CONFLICT (job_id) DO
UPDATE … WHERE` in `server-digest/src/store.rs` and the `GROUP BY 1, 2, 4` in `routes/media.rs`.

## What is left to write

1. On `feat/next-upkeep`: the Markdown export (Q73 item 16: `POST /v1/export/markdown`, `hdctl export`, the
   bot's `/export`, a job that is off by default), `docs/degradation.md` (item 12), the lines of
   `logging.md` and the runbook for `retention`, `secrets_check` and the `secret_*` alerts.
2. The Postgres tablespace of a part on a **Linux** host (`hdctl storage switch <n> --only database`);
   on Windows it is impossible, and the way there is in the runbook.
3. Small: an integration test of `secret_watch::pass`; `docs/backups.md` does not say that backups may be
   in several parts; media files of the copied months are not copied at a switch (by design: they
   stay in the older part, and wait when it is offline).

Then the code of Q72 and Q73 is written, and the next step is the owner's word to build it.

## When building is allowed again

Expect many small errors: about 40 commits were never compiled. In this order:

1. `cargo check --workspace --all-targets` in `server/`, then clippy, then `cargo test --workspace`.
   `Cargo.lock` was edited by hand: let cargo settle it, and look at the difference.
2. `uv sync --all-packages --locked`, pyright, pytest (ruff is clean).
3. The Docker tests (`cargo xtask server --docker`), every one: they hold the SQL of the migrations
   0005 to 0010 and the upserts.
4. The images, the stack, `hdctl doctor`, `hdctl check`; then the full gate, then `main` on the owner's
   word.
5. By hand on a spare folder: `deploy/storage.ps1 add`, a switch, `detach`, `attach`.

## Designing and reviewing against Q72 and Q73

- A new kind of data: does it have a text form, and a visible status when that is missing?
- A new process: does its log line carry what a later analysis of the project needs (duration,
  volume, outcome, the kind of error, model use)?
- New data on disk: is it in the backups (zip volumes of at most 4 GB), in the cleanup, in the
  retention settings, in the parts of a moved storage?
- A new action of the owner: a button in `/menu`, and a line in the runbook if it can break?
- A new dependency on the network, a graphics card or a model: is it in the table of what works
  without what, and in `hdctl doctor`?
- Something irreversible: only the owner's button, confirmed and audited, never a tool of the
  agent or MCP.

## Next, in order

1. What `task-checklist.md` left open.
2. The rest of the stand on this PC. Data in `C:\homedeck\data`, secrets in
   `C:\homedeck\secrets` (the owner agreed); `server/deploy/.env` is git-ignored and was written
   in the session's worktree: run `setup.ps1 -DataDir C:\homedeck\data` again in another checkout.
   With the owner's keys in the secrets folder and `telegram_ids` in `server.toml`: collector,
   bot, LiteLLM, agent. Downloads that need the owner's yes: BAAI/bge-m3 (about 2.3 GB, `docker
   compose --profile setup run --rm models`) and the three speech files `setup.ps1` names. Then
   the whole path: a voice message transcribed, a question answered with citations, a digest.
   `server/deploy/smoke/invented_archive.py` writes the invented chat; the check itself is still
   by hand (Q73, item 7, makes it one command).
3. Contract gaps: written, see "Unbuilt".
4. Q72, what is left: a check that video notes are really transcribed (needs the speech models).
5. Q73: see "What is left to write".
6. Updates of `redis` and `reqwest`, as a task of their own (no advisory asks for them).

## Waiting for the owner

- The keys (they put them into the secrets files themselves): the bot token, `api_id` and
  `api_hash`, one model provider; and the model downloads named above.
- Where data and secrets live on the target machine; its disk space and WSL.
- The archive fields `views`, `forwards`, `reactions`, `urls` (for the hot score) would change
  `homedeck-telegram` and `homedeck-chats`, whose format is promised byte for byte.
- Signing in to Telegram through the bot: keep it, or off by default.
- The specification's §13 questions, Q70 and Q71.

## Lessons

- A session is bound to its worktree: work there, push with
  its own branch, never edit the main checkout around the tools. A new worktree (a subagent's
  too) starts from `main`: when the work is on a branch, name it in a subagent's brief.
- Share the build cache: `CARGO_TARGET_DIR` at the main checkout's `server/target`,
  `CARGO_BUILD_JOBS` 8 to 12, one cargo build at a time (16 GB of memory).
- Python: `uv sync --all-packages --locked` in `server/python` (about 2 minutes, from the cache).
- Docker tests: `cargo xtask server --docker`, or in `server/`
  `cargo test --workspace --no-fail-fast -- --ignored --test-threads=4` (more threads start too
  many Postgres containers); in `server/python` with `HOMEDECK_INTEGRATION=1`. Run them all, the
  slow ones too: every one that had never been run hid a real defect (stack use, stop words,
  topics without Russian keywords). `docker desktop start` starts the engine.
- `server/target` grows by tens of gigabytes when several worktrees and dependency versions build
  into it (80 GB on 2026-12-21): delete its `debug` folder after a round of work.
- A deployment reached by another name than `localhost` or `agent` (a Tailscale address) must be
  listed in `[mcp] allowed_hosts` of `server.toml`, or MCP answers 403.
- An image that builds may still not run: CrispASR built, and missed its libraries. Run the
  program inside the image before calling it done.
- CrispASR is pinned (`CRISPASR_REF`); after raising it, run the program inside the image.
- The pre-commit hook is not installed in a worktree: format by hand.
- A patch for `git apply` written by Python on Windows needs `newline=""`.
- `AGENTS.md` is within 60 bytes of its budget: a longer rule goes into an extended module.

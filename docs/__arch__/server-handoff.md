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

**State as of 2026-12-21T16:55-03:00 (work resumed; three subagents are writing).** `main` (`68cd53c`) holds two kinds of code; newer, unbuilt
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
- Part branches from it, one per piece, each in `.claude/worktrees/next-<name>`; local until they
  are read by the lead and merged into `feat/server-next`, then their worktrees are removed:

  | Branch | What | State |
  |---|---|---|
  | `feat/next-report-tests` | tests and documents of the reports and the disk watch | the control API's unit tests (about 215) are merged; the rest is listed in "Where each piece stopped" |
  | `feat/next-doctor` | `hdctl doctor`, the one-command check | being finished (alpha): doctor, then `hdctl check`; **not merged** |
  | `feat/next-answers` | ratings of answers, then the spending guard | ratings merged; the guard being written (gamma) |
  | `feat/next-storage` | storage in parts, by `server/docs/storage-parts.md` | step 1 of 8 merged; steps 2 to 4 being written (beta) |
  | `feat/next-upkeep` | memory limits, light mode, retention, version, secrets, export | not started |
  | `feat/next-contracts` | the contract gaps, `CRISPASR_REF` | done, merged; its worktree is removed |

  All but `feat/next-doctor` stand at the tip of `feat/server-next`.
  `git log feat/server-next..feat/next-<name>` says what a branch holds. Migration numbers are
  given out so that the branches do not clash: 0006 ratings, 0007 spending, 0008 upkeep, 0009
  storage, 0010 the digest's job id (merged). **Three subagents at once** (owner, 2026-12-21, evening; it was two before): they share the usage limit.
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
   `medium` (owner, 2026-12-21). Every delivery is strictly reviewed; work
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

The control API's unit tests of all this are written and merged; what is still missing is in
"Where each piece stopped" below.

**Ratings of answers** (complete, with tests): migration `0006_answer_ratings.sql` (an id, the
alias and "from the cache" on `agent_turns`; one row per rated answer), `POST
/v1/answers/{id}/rating`, `agent/ratings.rs`, the bot's thumbs, `hdctl rate`, the weekly
report's `ratings`. Look first at `ADD COLUMN id bigserial UNIQUE` with the foreign key on it, and
clap's `#[value(name = "none")]`.

**Storage in parts, step 1** (`server_common::storage`, `homedeck_common/storage.py`,
`contracts/storage/keys.json`): the registry, part numbers in keys and media paths, which part is
online. Nothing uses it yet. A broken `storage.toml` is an error, never "one part": callers must
then delete nothing. Look first at the `toml` round trip of `jiff::Timestamp`.

**Contract gaps** (complete, with tests): the sign-in steps now leave the collector in the words the
bot and `hdctl` wait for (`code_sent`, `password_needed`, `signed_in`, `failed`; before this they
were `need_code`, …, so no sign-in could have finished), with `wait_seconds`; `CheckIssueWire.repaired`;
`DigestModeUpdate` and `SettingsPatch.confirm`; `SearchHit.link_public`; pictures in Python's
`ChatMessage`; the reason of `deferred` media; `DigestView.title`, and an edit that drops the heading
keeps the stored one; `digests.job_id` (migration 0010), so a job delivered again, or retried after a
failure, goes on with its own row; CrispASR pinned to `v0.8.61`. Look first at `ON CONFLICT (job_id) DO
UPDATE … WHERE` in `server-digest/src/store.rs` and the `GROUP BY 1, 2, 4` in `routes/media.rs`.

## Where each piece stopped

Take them up in this order, at most three at once; each brief names the branch and the section of
this file.

1. **`feat/next-report-tests`**, still to write: tests of `hdctl`'s `commands/report.rs`, of the
   Python side (`report_views.py`, `/report`, the `report_*` codes in `consumers.py`, the two client
   methods), of `routes/reports.rs`; Docker tests (migration 0005, the upsert with the log watermark
   run twice, both reports over seeded rows, the routes, one alert and not one every ten minutes);
   the test over the sources that neither `services/agent` nor `server-tools` can reach a cleanup;
   `logging.md`, the runbook's disk section, `contracts/http/control-api.md`.
2. **`feat/next-doctor`** (merge `feat/server-next` into it first). Written in
   `cli/hdctl/src/`: `layout.rs`, `doctor/{finding,render,stack,docker_api,docker,setup,secrets,
   models,disk,ports}.rs` with tests; **not wired in**, so never even parsed as part of the crate.
   Design: each check has an async `gather` that fills a facts enum and a pure `judge(facts) ->
   Vec<Finding>`; a warning or problem cannot be built without a fix; `Mode` is host or container,
   and what a mode cannot see is "not checked". To write: `doctor/services.rs` (`/healthz`,
   `/readyz`, the failing dependency), `doctor/clock.rs`, `doctor/model_calls.rs` (`--models`),
   `doctor/mod.rs`, the wiring in `main.rs`, `args.rs`, `commands/mod.rs` before the token is
   resolved, README and runbook. Then the one-command check, not started. The lead's decision for
   its cleanup: a narrow control API call that purges only the reserved test chat from the index
   (confirmed and audited like a cleanup), not emptied files that the indexer happens to notice.
   Unverified: `jiff::fmt::rfc2822::parse`, `TimeZone::iana_name`, the named pipe client.
3. **`feat/next-answers`**: the spending guard (item 3 below), migration `0007`.
4. **`feat/next-storage`**: steps 2 to 8 of the design.
5. **`feat/next-upkeep`**: items 4 to 7 below.

## What is left to write

In this order; one item, one branch or a few commits. Each is specified in
`server/docs/conventions.md`; the notes here are what is already known.

1. `hdctl doctor` (Q73 item 4) and the one-command check (item 7). The CLI only
   (`server/cli/hdctl`): `doctor` looks at Docker, the secrets folder (present and not empty, never
   the content), model files, disk space, ports, `/healthz` and `/readyz` of every service, an
   API key by one tiny model call through LiteLLM; every finding with what to do. The check writes
   `server/deploy/smoke/invented_archive.py`'s chat, waits for the index, searches, asks the
   agent, cleans up after itself.
2. Ratings of answers (item 10): **written, unbuilt** on `feat/next-answers` (migration 0006,
   `POST /v1/answers/{id}/rating`, the bot's thumbs, `hdctl rate`, `agent.rate` log line, the
   weekly report's `ratings`). Look first at `ALTER TABLE agent_turns ADD COLUMN id bigserial UNIQUE`,
   the `FOR UPDATE` in `agent/ratings.rs`, and `answer_ratings` being in `DATA_TABLES` of
   `cleanup/database.rs` (added, so the TRUNCATE of `agent_turns` works).
3. The spending guard (item 9): **written, unbuilt** on `feat/next-answers` (migration 0007,
   `[spending]` in `server.toml`, `server_common::spending` and `homedeck_common/spending.py`, the
   ledger `server_db::spending::PgSpending`, `GET /v1/spending`, `hdctl spending`, the bot's
   `/spending`, the control API's `spending::watch` raising `spending_warn`, `spending_limit`,
   `models_exhausted`, `models_recovered`). Look first at: `LlmClient::chat_degrading` and its call
   sites (agent `run.rs`, digest `editorial.rs`, `link_tool.rs`); the `x-litellm-attempted-fallbacks`
   header (assumed, never seen against a real LiteLLM: if it is absent a fallback is not noticed,
   only a 429 or a 5xx counts as the chain running out); the `$3::bigint` casts in
   `server-db/src/spending.rs` and `spending.py`; `model_spending` and `model_chain_days` being in
   `DATA_TABLES` of `cleanup/database.rs`. The count is read per alias, never per provider; a count
   that cannot be read refuses a limited call (fail closed).
4. Memory limits and the light mode (item 8): `mem_limit` in `compose.yaml` from what was measured
   (eight services took 320 MB; the enricher needs about 3 GB for bge-m3), and
   `deploy/machines/light.env` without `media`.
5. Retention in one place (item 13): `[retention]` in `server.toml`; today `[backup] keep` and
   `keep_logs`, link pages 30 days in the indexer, nothing for transcripts.
6. A version and "what's new" (item 14), secret reminders (item 15: the bot can ask Telegram, LiteLLM
   can try each key; the control API has no way out), the Markdown export (item 16: digests, saved
   answers and reports into `exports/`, Obsidian front matter).
7. The table of what works without what (item 12): a document, after the first run with keys.
8. Storage in parts (Q72 item 4, second half): the design is written, `server/docs/storage-parts.md`,
   and told to the owner; the code follows it in eight steps (shared module; the collector's
   switch; the indexer; transcriber and vision; the control API; the doors; `storage.ps1`;
   documents). The rule that matters most: a part that is not online never causes a deletion.
9. The contract gaps: **written, unbuilt, merged**.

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
4. Q72, what is left: disk watch and storage in parts (the largest; containers see only what is
   mounted, so moving to a new disk means recreating them with another mount), cleanup buttons,
   a check that video notes are really transcribed.
5. Q73, what is left: the morning report, `hdctl doctor`, the one-command check, container memory
   limits and the light mode, the spending guard, ratings of answers, the weekly evolution report,
   the table of what works without what, retention settings, a version with "what's new", secret
   reminders, the Markdown export. Done: `/menu`, the runbook, the handoff in the repository;
   the restore check is in the unbuilt backups.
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

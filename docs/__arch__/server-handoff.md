# HomeDeck Server — state and handoff

The state of `server/` between sessions (owner decision Q73, item 6). Every session reads it
first and leaves it true at its end; history is in git, so nothing here is a log. The plan is
`ROADMAP.md` §17, the decisions are `open-questions.md`, the current task is
`task-checklist.md`.

**State as of 2026-12-21T16:15-03:00.** Everything is in `main`, merged by the owner's word; there
is no other branch. `main` holds two kinds of code:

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

- `main`, nothing else. The code is `server/`: its own Cargo workspace, and a uv workspace in
  `server/python`. New work takes a branch from `main`, as everywhere in this repository.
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
5. Subagents run on Claude Sonnet 5.5 and every delivery is strictly reviewed; work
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
3. Contract gaps: `wait_seconds` in `CollectorReply::Login`, `CheckIssueWire.repaired`, `confirm`
   in `DigestModeView`/`SettingsPatch`, `SearchHit.link_public`, a multimodal `ChatMessage` in
   Python, the `deferred` status in `/media`, the digest's heading, a repeated digest build
   creating a new row.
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
- CrispASR is cloned from its `main` (`CRISPASR_REF`): pin it to a release.
- The pre-commit hook is not installed in a worktree: format by hand.
- A patch for `git apply` written by Python on Windows needs `newline=""`.
- `AGENTS.md` is within 60 bytes of its budget: a longer rule goes into an extended module.

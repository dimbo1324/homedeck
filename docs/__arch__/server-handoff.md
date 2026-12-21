# HomeDeck Server — state and handoff

The state of `server/` between sessions (owner decision Q73, item 6). Every session reads it
first and leaves it true at its end; history is in git, so nothing here is a log. The plan is
`ROADMAP.md` §17, the decisions are `open-questions.md`, the current task is
`task-checklist.md`.

> **You are another assistant continuing this work? Start here.** In this order: read this file
> to the end; `server/docs/conventions.md` (above all the owner's requirements Q72 and Q73);
> `task-checklist.md`; then `git log -15 --date=iso-strict --format="%h %cd %s"`. Commit small, never
> push to `main` without the owner's word, and leave this file true when you stop.

**State as of 2026-12-21T19:29-03:00.** Everything is in `main`; there is no other branch and one checkout, the
repository's own folder. Two sessions worked side by side on 2026-12-21; that is over.

## What was done on 2026-12-21

The code of Q72 and Q73 had been written without a compiler (68 commits). It was built, tested, run and
repaired in one day:

- **Built**: the whole workspace compiles, clippy with warnings denied is clean. The production code
  compiled at the first try; the errors were in tests.
- **Tests**: 2,031 Rust tests with the container ones; 2,027 passed in the full run, the other four were
  repaired and passed on their own. Python 3.12: 3,028 passed, 1 skipped, the container ones included;
  ruff and pyright clean. The fixes made after those runs were tested in their own crates only.
- **Images**: all ten build, and each Python program and the speech engine start inside theirs.
- **The stack ran** on this PC (profile `cpu`, no keys, no models): migrations 0005 to 0010, `hdctl
  doctor` on the host and in a container, `hdctl check` ("All works", the question to the agent skipped for
  want of a key), a backup and its restore check, both reports, the Markdown export, `storage join`, a
  reindex, the daily secret check, a cleanup of the archive and the exports.
- **Found by running it, and repaired**: LiteLLM needs two to three minutes for its first migrations and
  was called unhealthy, so the agent was never created; `doctor` in a container measured the
  container's own disk; an empty provider key raised "no longer accepted"; an empty `tg_api_id` was an
  error instead of "not configured"; the agent did not mount `server.toml` and so ignored the spending
  limits; a digest item did not step down at the limit; history deleted by the disk guard raised no alert.
- **Written**: reports as text in the export, the alert `disk_freed` with its Russian text, tests of the
  secret check and of the digest's step down.

**Not run: `cargo xtask gate`.** The owner asked for the merge at once (2026-12-21). It last passed at
`2eb55ef`. The next session starts with it, before any new work.

## Where things are

- The code is `server/`: its own Cargo workspace, and a uv workspace in `server/python` (Python
  3.12, pinned by `.python-version`: the images use it, and without the pin uv took 3.14).
- New work takes a branch from `main`, as everywhere in this repository. Migrations 0001 to 0010 are
  applied; the next number is 0011.
- Rules: `server/docs/conventions.md` (with the owner's requirements Q72 and Q73),
  `server/docs/logging.md`, `server/docs/architecture.md`; the specification is
  `server/docs/SPEC.md`.
- The stand of this PC: data in `C:\homedeck\data`, secrets in `C:\homedeck\secrets`.
  `server/deploy/.env` is git-ignored: `setup.ps1` writes it in a checkout that has none.

## Owner instructions in force

1. Building, container images, running and experiments are allowed (Q71); ask at the start of a session
   whether the laptop is free for it, because a build takes most of its 16 GB.
2. Logging of every process is a standing goal, wider and deeper step by step.
3. The likely server is an ASUS TUF Gaming F16 FX607VJ (Core 5 210H, 16 GB, RTX 3050 6 GB, one
   512 GB NVMe, Windows 11 Home without WSL; 35 GB free on `C:` and 13 GB on `D:`), and the same
   code runs on a PC without an NVIDIA card. The data stays on `C:` (2026-12-21). Below 15 GB free
   the collector deletes the oldest archive files, all but the last 30 days, until 17 GB are free (`disk`
   in `telegram.json`); the owner knows, and gets the alert `disk_freed` each time.
4. Cloud model APIs are always connected. A `local_only` chat never reaches a cloud model:
   without a local model its steps are skipped and reported as skipped (the lead's reading, the
   owner's to reverse).
5. The lead runs on Claude Opus 5.6 at effort `high`, subagents on Claude Sonnet 5.6 at effort
   `medium` (owner, 2026-12-21), pinned as `claude-sonnet-5-6` in `.claude/agents`. The app reads the
   definitions from the checkout a session starts in. Every delivery is strictly reviewed.
6. Touch nothing of Telegram on this machine; stop no process that is not ours.
7. Reports to the owner are Russian, files are English.
8. `main` takes a merge on the owner's explicit word, after a green `cargo xtask gate`.
9. Near the end of the 5-hour usage limit, bring the work to a logical end, update this file,
   and leave on the owner's desktop only a short Russian pointer to it.
10. The requirements of Q72 and Q73 bind every task.
11. The secrets folder is the owner's: never read or show a value. No model is downloaded without
    their yes.

## Never tried

- **Collector and bot**: no keys (`tg_api_id`, `tg_api_hash`, `bot_token`), and `owner.telegram_ids` still
  has the example id.
- **Answers, digests, link summaries**: no model provider's key. LiteLLM's reply header
  `x-litellm-attempted-fallbacks` (`llm.rs`) was never seen; the answer of its `GET /health` was, with
  empty keys, and is read rightly.
- **Enricher** (search by meaning, topics): `BAAI/bge-m3`, about 2.3 GB, `docker compose --profile setup run
  --rm models`.
- **Transcriber**: the three speech files `setup.ps1` names.
- **`up` on an empty database with the longer start period of LiteLLM**, and the last rebuilt images: the
  stack that ran was built before the last fixes (`doctor`, `tg_api_id`, the secret check).
- **A switch of the archive to a second part on a live system** (the owner skipped it): `storage.ps1` was tried on real Docker
  with stand-in containers, the collector's and the control API's halves by their own tests;
  `refresh` after its last fix only with a stub docker.

## What is left to write

1. The Postgres tablespace of a part on a **Linux** host (`hdctl storage switch <n> --only database`,
   `docs/storage-parts.md`, "The database"). It has no use on Windows, and `storage.ps1` is Windows only:
   it needs a host script for Linux first. Worth doing only if the server moves to Linux.
2. Media files of the copied months are not copied at a switch (by design: they stay in the older part,
   and wait when it is offline).
3. Updates of `redis` and `reqwest`, as a task of their own (no advisory asks for them).

## Next, in order

1. `cargo xtask gate`, and the images again (`docker compose build`).
2. With the owner's keys and `telegram_ids`: collector, bot, LiteLLM, agent; then `hdctl doctor --models`
   and `hdctl check`, whose question to the agent has been skipped so far.
3. With their yes to the downloads: enricher and transcriber, then the whole path: a voice message and a
   video note transcribed (Q72, item 2), a question answered with citations, a digest.
4. The likely server: `setup.ps1` there, both watermarks looked at first (35 GB free).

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

## Waiting for the owner

- The keys (they put them into the secrets files themselves) and the model downloads named above.
- The disk space and WSL of the target machine (data and secrets live under `C:\homedeck`).
- The archive fields `views`, `forwards`, `reactions`, `urls` (for the hot score) would change
  `homedeck-telegram` and `homedeck-chats`, whose format is promised byte for byte.
- Signing in to Telegram through the bot: keep it, or off by default.
- The specification's §13 questions, Q70 and Q71.

## Lessons

- One cargo build at a time (16 GB of memory), `CARGO_BUILD_JOBS` 8. In a worktree, share the cache:
  `CARGO_TARGET_DIR` at the main checkout's `server/target`. It grows by tens of gigabytes: delete its
  `debug` folder after a round of work.
- `cargo clippy --fix` removes a re-export that only a test uses: build the tests after it.
- In `proptest`, `prop_assert!` puts its expression into a format string: braces inside it do not compile.
- Python: `uv sync --all-packages --locked` in `server/python`, then `uv run --no-sync …`. The enricher's
  topic tests take about five minutes the first time (numba compiles).
- Docker tests: `cargo xtask server --docker`, or in `server/`
  `cargo test --workspace --no-fail-fast -- --include-ignored --test-threads=4` (about 15 minutes; more
  threads start too many Postgres containers); in `server/python` with `HOMEDECK_INTEGRATION=1`. Run them
  all: every one that had never been run hid something. `docker desktop start` starts the engine.
- The disk watch tells volumes apart on Unix only: its container test proves nothing on Windows, the
  running stack does.
- A deployment reached by another name than `localhost` or `agent` (a Tailscale address) must be
  listed in `[mcp] allowed_hosts` of `server.toml`, or MCP answers 403.
- An image that builds may still not run: run the program inside the image before calling it done.
  CrispASR is pinned (`CRISPASR_REF`); after raising it, do that again.
- Without a bot token or the search model the bot and the enricher restart for ever and take a core
  each: `docker compose stop bot enricher` until they have what they need.
- The pre-commit hook is not installed in a worktree: format by hand.
- `AGENTS.md` is within 60 bytes of its budget: a longer rule goes into an extended module.

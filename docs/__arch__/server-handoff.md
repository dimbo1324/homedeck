# HomeDeck Server — state and handoff

The state of `server/` between sessions (owner decision Q73, item 6). Every session reads it
first and leaves it true at its end; history is in git, so nothing here is a log. The plan is
`ROADMAP.md` §17, the decisions are `open-questions.md`, the current task is
`task-checklist.md`.

**State as of 2026-12-21T00:40-03:00.** The code base is written, builds and passes its unit
tests; the whole system has never been started.

## Where things are

- Branch `feat/server-foundation` (pushed); `main` is untouched. The code is `server/`: its own
  Cargo workspace, and a uv workspace in `server/python`.
- Rules: `server/docs/conventions.md` (with the owner's requirements Q72 and Q73),
  `server/docs/logging.md`, `server/docs/architecture.md`; the specification is
  `server/docs/SPEC.md`.
- The owner's main checkout holds uncommitted Python changes identical to commits
  `7478426`..`a753017`; `git pull --ff-only` there needs them discarded first, with the owner's
  consent.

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
8. `main` waits for a green `cargo xtask gate` and the owner's explicit word.
9. Near the end of the 5-hour usage limit, bring the work to a logical end, update this file,
   and leave on the owner's desktop only a short Russian pointer to it.
10. The requirements of Q72 and Q73 bind every task.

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
2. The stand on this PC (profile `cpu`): `deploy/setup.ps1`, images, `docker compose up`,
   `/healthz`, logs, one trace across services, an invented archive indexed and searched. Needs
   the owner's answer on where data and secrets live (asked on 2026-12-20, "later").
3. Contract gaps: `wait_seconds` in `CollectorReply::Login`, `CheckIssueWire.repaired`, `confirm`
   in `DigestModeView`/`SettingsPatch`, `SearchHit.link_public`, a multimodal `ChatMessage` in
   Python, the `deferred` status in `/media`, the digest's heading, a repeated digest build
   creating a new row.
4. A dispatcher-level test that a stranger gets no reply: `build_dispatcher` attaches
   module-level routers, so a second call in one process fails; make it repeatable first.
5. Q72: zip backups of at most 4 GB (`control-api/src/backup.rs` writes one `pg_dump -Fc`),
   prompt presets, disk watch and storage in parts, cleanup buttons; check that video notes are
   really transcribed.
6. Q73, the cheap ones first: the runbook, `/menu`, the morning report, the restore drill.
7. `cargo deny` advisories for `server/`, the licence of `rmcp`; dependency updates (rmcp,
   async-nats, testcontainers, redis, reqwest) as a task of their own.

## Waiting for the owner

- Where data and secrets live on this PC and on the target machine; its disk space and WSL.
- The archive fields `views`, `forwards`, `reactions`, `urls` (for the hot score) would change
  `homedeck-telegram` and `homedeck-chats`, whose format is promised byte for byte.
- Signing in to Telegram through the bot: keep it, or off by default.
- The specification's §13 questions, Q70 and Q71.

## Lessons

- A session is bound to its worktree: work there, push with
  `git push origin HEAD:feat/server-foundation`, never edit the main checkout around the tools. A
  new worktree (a subagent's too) starts from `main`, where there is no `server/`: first
  `git merge --ff-only origin/feat/server-foundation`, and name the commit in a subagent's brief.
- Share the build cache: `CARGO_TARGET_DIR` at the main checkout's `server/target`,
  `CARGO_BUILD_JOBS` 8 to 12, one cargo build at a time (16 GB of memory).
- Python: `uv sync --all-packages --locked` in `server/python` (about 2 minutes, from the cache).
- Docker tests: `cargo test --workspace --no-fail-fast -- --ignored --test-threads=4`; more
  threads start too many Postgres containers. They find what unit tests cannot (stack use, stop
  words, the platform), so run them.
- The pre-commit hook is not installed in a worktree: format by hand.
- A patch for `git apply` written by Python on Windows needs `newline=""`.
- `AGENTS.md` is within 60 bytes of its budget: a longer rule goes into an extended module.

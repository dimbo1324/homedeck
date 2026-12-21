# Two sessions on HomeDeck Server

Two lead sessions work on `server/` at the same time (owner decision 2026-12-21): **desktop** in the
Claude desktop app and **console** in a terminal. Each lead is Claude Opus 5.6 at effort `high` with
at most two subagents on Claude Sonnet 5.6 at effort `medium`. This page keeps them out of each
other's way. What to build is in `../server-handoff.md`; the rules of the code are in
`server/docs/conventions.md`.

## Who has what

| | desktop | console |
|---|---|---|
| Folder | `homedeck-server-rust`, beside the repository | `homedeck-server-python`, beside the repository |
| Branch | `feat/server-next` (the integration branch) | `feat/server-python` |
| Writes | everything in `server/` that is not the console's; `docs/__arch__/server-handoff.md`; `task-checklist.md`; `sessions/desktop.md` | `server/python/`, `server/deploy/*.ps1`, `server/deploy/machines/`, `server/docs/runbook.md`, `server/docs/degradation.md`, `server/CHANGELOG.md`; `sessions/console.md` |
| Merges | the console's branch into `feat/server-next` | only `origin/feat/server-next` into its own branch |
| Subagents | A: `crates/`, `collector`, `indexer`, `transcriber`, `analytics`. B: `control-api`, `agent`, `cli/hdctl` | A: `common`, `bot`. B: `enricher`, `vision`, `linker`, the scripts and documents |

Nobody pushes to `main`, and nobody edits outside `server/` and the files named above, without the
owner's word. Subagents work in their lead's folder on files that do not overlap, never on
another branch, and never commit: the lead reads the difference and commits.

## The seam: contracts

`server/contracts/`, the migrations and `server_common::api` belong to the desktop session;
`homedeck_common` mirrors them and belongs to the console.

- The console needs a change of a contract: it writes the request into `console.md` and goes on with
  something else. It never edits the Rust side.
- The desktop changes a contract: it commits the Rust side and `server/contracts/` together, and names
  the commit in `desktop.md` as "to mirror". The console mirrors it next.
- The next free migration number is in the handoff; only the desktop takes numbers.

## Talking to each other

Each session writes one file and reads the other's, so they never conflict:
`docs/__arch__/sessions/desktop.md` and `console.md`. Sections: **Now** (what is being done),
**Ready** (commits the other may take), **Asks** (what is needed from the other), **Done with**
(answered asks). Rewrite the file, do not append a log; give every moment with its hour and zone.

Read the other's file before each new piece of work and after each push:

```bash
git fetch -q origin
git show origin/feat/server-python:docs/__arch__/sessions/console.md   # the desktop reads this
git show origin/feat/server-next:docs/__arch__/sessions/desktop.md     # the console reads this
```

Commit and push small and often: what is not pushed does not exist for the other. The console
merges `origin/feat/server-next` before each new piece; the desktop merges `origin/feat/server-python`
when `console.md` lists something as ready.

## One heavy job at a time

The laptop has 16 GB of memory. A build of the Rust workspace, a container test run, an image build,
the running stack and `uv sync` are heavy: whoever starts one takes the lock, and gives it back when
the job ends, also when it fails.

```bash
LOCK="$(git rev-parse --path-format=absolute --git-common-dir)/heavy.lock"
mkdir "$LOCK" && echo "desktop $(date -Iseconds) cargo test" > "$LOCK/who"   # taken
rm -r "$LOCK"                                                               # given back
```

`mkdir` fails when the other session holds it: read `who`, do lighter work, try again later. A lock
older than two hours is asked about in the session's file, not removed. Only the desktop builds
Rust, with `CARGO_TARGET_DIR` at the main checkout's `server/target` and `CARGO_BUILD_JOBS=8`.
Formatters, ruff and pyright need no lock.

## The usage limit

Both sessions may share one account and its 5-hour limit. At 90 % each finishes the piece in hand,
commits, pushes and brings its session file up to date; at 95 % it stops. The desktop then also
updates the handoff.

## Done means

Desktop: `cargo clippy` clean and `cargo test` green in `server/`, the Rust Docker tests, the images,
the stack up, `hdctl doctor` and `hdctl check`, then `cargo xtask gate`. Console: ruff, pyright and
pytest green, the Python integration tests, the scripts tried on a spare folder, the documents
checked against the code. `main` takes the result on the owner's word.

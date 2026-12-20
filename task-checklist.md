# Task Checklist

**Task:** Take HomeDeck Server from written source to a system that builds, passes its tests
and starts: first compile, debugging, container images; adapt the workers to different
machines; introduce logging of every process that can later be widened and deepened (owner
instructions 2026-12-20, below).

**Date:** 2026-12-20
**Branch:** `feat/server-foundation`

Owner instructions in force (2026-12-20, recorded as Q71 in `docs/__arch__/open-questions.md`):
compiling, building images, running and experimenting are allowed now; logging is a standing
goal, introduced step by step; the likely server is an ASUS TUF F16 (16 GB RAM, RTX 3050 6 GB),
but the same code must run on a PC without an NVIDIA card; cloud model APIs are always
connected. Merging into `main` waits for a green gate and an explicit owner instruction.

The previous task (writing the code base) ended with its tests written and committed
unbuilt; what it left open is carried into this list.

## Preparation

- [+] The unfinished tests of the previous session reviewed, committed and pushed
- [+] Decisions recorded (Q71), this checklist committed

## First build (Rust)

- [+] Dependencies resolve; `Cargo.lock` committed (sqlx 0.9.1: 0.8 conflicted with rusqlite)
- [-] `cargo check` clean for the workspace and its tests; `clippy -D warnings` not run yet
- [+] Unit tests pass: 877 of 886 at the first run; the 9 fixed (4 code defects, 5 wrong tests) and their crates re-run green
- [-] Docker tests: server-common (bus, GPU lock, NATS) pass; the Postgres ones of the other crates not run yet
- [-] `cargo deny`: licences, bans and sources pass; advisories not run yet

## First build (Python)

- [+] `uv.lock` committed; `uv sync` works
- [-] `ruff`, `pyright`, `pytest`: a subagent worked on it in the main checkout; uncommitted, unreviewed (handoff file)
- [-] Missing tests for the bot and vision: started by the same subagent, unreviewed

## Machine profiles

- [+] A machine's abilities (processor, memory, graphics card) are one typed description (`server_common::machine`)
- [-] Workers choose from it: not yet (transcriber threads and model, enricher batch and threads)
- [+] Compose runs with and without an NVIDIA card, and without a local model (`deploy/machines/`, `setup.ps1`)
- [-] Without a local model a `local_only` chat is never sent to a cloud model: the rule and its tests are in `privacy::check` (Rust); its callers do not yet degrade gracefully, and Python is not mirrored

## Logging

- [-] One vocabulary and one configuration, adjustable while running: Rust done (`server_common::logging`, `docs/logging.md`); Python not mirrored yet
- [-] Processes traced with a trace id across services: the bus, HTTP, model calls and the GPU lock done; the services partly (a subagent's unreviewed work)
- [+] Privacy of logs tested (field names, credentials in strings, length; HTTP paths and queries never logged)
- [-] Every service adopted: partly; the document is `docs/logging.md`

## Defects carried over

- [-] Search with stop words and `pg_dump` fixed; the smaller contract gaps not done
- [-] Archive fields (`views`, `forwards`, `reactions`, `urls`): not done; needs the owner (ChatImport byte-for-byte parity)

## Running it

- [-] Images and the running stack: not done
- [-] End-to-end check: not done

## Completion

- [+] `cargo xtask gate` covers `server/` (sections `server rust`, `server python`; `cargo xtask server`); rules and AGENTS.md updated; the full gate not run
- [+] Checklist filled; the session ended on usage limits, handed over in `HomeDeck-Server-handoff-2.txt` on the owner's desktop

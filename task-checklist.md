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
- [ ] Decisions recorded (Q71), this checklist committed

## First build (Rust)

- [ ] Dependencies resolve; `Cargo.lock` committed
- [ ] `cargo check`, then `clippy -D warnings`, clean for the workspace and its tests
- [ ] Unit tests pass
- [ ] Docker tests (Postgres, NATS) pass
- [ ] `cargo deny check` with the root `deny.toml`

## First build (Python)

- [ ] `uv.lock` committed; `uv sync` works
- [ ] `ruff`, `pyright` and `pytest` clean
- [ ] Missing tests written: the bot's remaining handlers and publisher, vision's handler

## Machine profiles

- [ ] A machine's abilities (processor, memory, graphics card) are one typed description
- [ ] Workers choose engine, model, batch and threads from it; every choice can be overridden
- [ ] Compose runs with and without an NVIDIA card, and without a local model
- [ ] Without a local model a `local_only` chat is still never sent to a cloud model

## Logging

- [ ] One event vocabulary and one configuration for Rust and Python, adjustable without a rebuild
- [ ] Every process traced: start, end, duration, outcome, with a correlation id across services
- [ ] Privacy: a test proves no text, name, phone number, code or token reaches a log
- [ ] Every service adopted; a document says how to widen and deepen it

## Defects carried over

- [ ] Search with stop words; `pg_dump` older than the server; the smaller contract gaps
- [ ] Archive fields the hot score needs (`views`, `forwards`, `reactions`, `urls`)

## Running it

- [ ] Images build; the stack starts and reports healthy on this PC
- [ ] An end-to-end check on invented data: archive → index → search

## Completion

- [ ] `cargo xtask gate` covers `server/`; documents and rule modules updated
- [ ] Checklist filled with `+`/`-`; final report (Russian)

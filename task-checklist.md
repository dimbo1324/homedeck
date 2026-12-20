# Task Checklist

**Task:** HomeDeck Server, second session of the 2026-12-20 task (the first one ended on usage
limits; its filled checklist is commit `4ad5215`, its handoff `HomeDeck-Server-handoff-2.txt`
on the owner's desktop). Bring the subagents' unreviewed work into the branch, review and
commit it; log the processes of the remaining services and mirror the logging in Python; let
the workers adapt to the machine; run the Docker tests and the gate.

**Date:** 2026-12-20, started 18:34 -03:00
**Branch:** `feat/server-foundation` (worked in the worktree branch
`claude/homedeck-server-patches-4ac589`, fast-forwarded from it and pushed back to it)

Owner instructions in force: Q71 in `docs/__arch__/open-questions.md` (building, running and
experimenting allowed; logging of every process is a standing goal; workers adapt to machines
with and without an NVIDIA card; cloud model APIs always connected, a `local_only` chat never
reaches one; subagents on Sonnet with strict review; Telegram on this machine untouched;
merging into `main` waits for a green gate and the owner's word).

## Preparation

- [ ] The two carried-over patches (Rust services' logging; Python fixes, lint and tests)
      applied in one checkout and checked identical to the live copies they came from
- [ ] This checklist committed

## The carried-over work, reviewed and committed

- [ ] Rust: services log their processes (server-db, indexer, transcriber, collector,
      analytics); review corrections made; their tests pass
- [ ] Rust: `clippy -D warnings` clean for the whole server workspace
- [ ] Rust: the server workspace formatted by rustfmt (a commit of its own)
- [ ] Python: hand-made changes reviewed apart from the mechanical ones; `ruff check`,
      `ruff format --check`, `pyright`, `pytest` pass

## Logging (wider: the services not yet adopted)

- [ ] agent: `agent.ask`, `agent.tool`, `agent.digest_job`, with a test; the forbidden field
      name `code` replaced
- [ ] control-api: its processes; the forbidden field name `code` in `monitor.rs` replaced
- [ ] server-tools and server-digest
- [ ] Python mirror of `server_common::logging`: the same line, `process()` with `note()` and
      `skipped()`, the trace header on the bus, the guard from `guard.json` (a test compares
      the lists), `[logging]` of `server.toml` read again while running

## Machine profiles in the workers

- [ ] transcriber: threads and default model from `server_common::machine`
- [ ] enricher: batch size and torch threads from the machine
- [ ] Python mirror of `machine` and of the privacy rule (alias `small`,
      `LocalModelUnavailable`); callers of `privacy::check` degrade gracefully

## Verification

- [ ] Docker tests with Postgres and NATS (`cargo xtask server --docker`)
- [ ] Images built and the stack started on this PC: needs the owner's answer on where the
      data and secrets folders live
- [ ] `cargo xtask gate`, full

## Completion

- [ ] Architecture and state documents updated where the system's shape changed
- [ ] Checklist filled; report to the owner

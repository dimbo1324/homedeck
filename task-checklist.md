# Task Checklist

**Task:** HomeDeck Server, desktop session: build and prove what was written without a compiler,
then write what "What is left to write" in `docs/__arch__/server-handoff.md` lists. The owner
allowed building in the prompt of this session. (The previous filled checklist is commit
`dab5c7e`.)

**Date:** started 2026-12-21T17:47-03:00
**Branch:** `feat/server-next`, merged into `main` at the end on the owner's word.

## Preparation

- [+] This checklist committed

## Building and proving

- [+] `cargo check --workspace --all-targets`; `Cargo.lock` settled and its difference read
- [+] `cargo fmt`, clippy with warnings denied
- [+] `cargo test --workspace`
- [+] The Rust tests that need Docker, every one (four failed, were repaired and rerun)
- [+] The images build and their programs run
- [+] The stack is up; `hdctl doctor`; `hdctl check` (without keys and models: the agent's answer,
      collection, speech and search by meaning were not tried)
- [-] `cargo xtask gate`, full: not run, the owner asked for the merge at once

## What is left to write

- [+] Reports as text in the Markdown export
- [-] The database tablespace of a part on a Linux host: of no use on the owner's Windows machines, see the
      handoff
- [+] An integration test of `secret_watch::pass`; `docs/backups.md` on backups in several parts

## Completion

- [+] The console session's commits and its unfinished work taken over; the owner closed it
- [-] A switch to a second storage part on the live stack: skipped, the owner was in a hurry
- [+] The handoff says what is true; merged into `main` on the owner's word; report to the owner (Russian)

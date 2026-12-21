# Task Checklist

**Task:** HomeDeck Server, desktop session: build and prove what was written without a compiler,
then write what "What is left to write" in `docs/__arch__/server-handoff.md` lists. The owner
allowed building in the prompt of this session. (The previous filled checklist is commit
`dab5c7e`.)

**Date:** started 2026-12-21T17:47-03:00
**Branch:** `feat/server-next`. `main` is not touched.

## Preparation

- [ ] This checklist and `sessions/desktop.md` committed

## Building and proving

- [ ] `cargo check --workspace --all-targets`; `Cargo.lock` settled and its difference read
- [ ] `cargo fmt`, clippy with warnings denied
- [ ] `cargo test --workspace`
- [ ] The Rust tests that need Docker, every one
- [ ] The images build and their programs run
- [ ] The stack is up; `hdctl doctor`; `hdctl check`
- [ ] `cargo xtask gate`, full

## What is left to write

- [ ] Reports as text in the Markdown export
- [ ] The database tablespace of a part on a Linux host
- [ ] An integration test of `secret_watch::pass`; `docs/backups.md` on backups in several parts

## Completion

- [ ] The console's ready commits merged
- [ ] The handoff and `sessions/desktop.md` say what is true; report to the owner (Russian)

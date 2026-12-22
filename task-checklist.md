# Task Checklist

**Task:** HomeDeck Server leaves this repository (owner, 2026-12-22): `server/` becomes a repository of its own, to
be rewritten in Go. Here: remove it, keep everything else working, make the documents true. (The previous
filled checklist is commit `e6a04ac1`.)

**Date:** started 2026-12-22
**Branch:** `chore/split-server`; merged into `main` and pushed on the owner's word of 2026-12-22, without the gate.

## Preparation

- [+] The server, its specification and its decisions are complete in the new folder, compared file by file
- [+] This checklist committed

## Removal

- [+] `server/` and its handoff document removed from the tree
- [+] The gate and the task runner: the sections `server rust` and `server python`, the command `server`
- [+] Root `Cargo.toml`, `.prettierignore`

## Documents

- [+] `ROADMAP.md` §17, the decision of 2026-12-22 in `open-questions.md`
- [+] Rule modules, `.ai/CHANGELOG.md`, `AGENTS.md` regenerated
- [+] No reference to a removed file is left

## Verification

- [+] `xtask` alone: formatted, clippy clean, 118 tests passed; `selftest` of the dev scripts; `AGENTS.md` in sync;
      `Cargo.lock` unchanged and valid
- [-] `cargo xtask gate`, full: not run. It is a cold build of the whole workspace (no build cache on this machine), and it
      cannot be green now: `cargo deny` reports RUSTSEC-2026-0706 in `git2` 0.21.0 (fixed in 0.22.0). `Cargo.lock` is the same as
      on `main`, so `main` has it too; it has nothing to do with the server. An update of `git2` is a task of its own

## Completion

- [+] Report to the owner (Russian)

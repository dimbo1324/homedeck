# Task Checklist

**Task:** HomeDeck Server leaves this repository (owner, 2026-12-22): `server/` becomes a repository of its own, to
be rewritten in Go. Here: remove it, keep everything else working, make the documents true. (The previous
filled checklist is commit `e6a04ac1`.)

**Date:** started 2026-12-22
**Branch:** `chore/split-server`; merging and pushing wait for the owner's word.

## Preparation

- [ ] The server, its specification and its decisions are complete in the new folder, compared file by file
- [ ] This checklist committed

## Removal

- [ ] `server/` and its handoff document removed from the tree
- [ ] The gate and the task runner: the sections `server rust` and `server python`, the command `server`
- [ ] Root `Cargo.toml`, `.prettierignore`

## Documents

- [ ] `ROADMAP.md` §17, the decision of 2026-12-22 in `open-questions.md`
- [ ] Rule modules, `.ai/CHANGELOG.md`, `AGENTS.md` regenerated
- [ ] No reference to a removed file is left

## Verification

- [ ] `cargo xtask gate`

## Completion

- [ ] Report to the owner (Russian)

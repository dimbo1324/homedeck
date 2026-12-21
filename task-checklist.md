# Task Checklist

**Task:** HomeDeck Server, fourth session: the first of the owner's requirements Q72 and Q73,
chosen because they need neither the owner's keys nor a model download. (The third session's
filled checklist is commit `ce718c8`.)

**Date:** 2026-12-21, started 15:12 -03:00
**Branch:** `feat/server-foundation` (worked in the worktree branch
`claude/homedeck-server-patches-4ac589`). Merging into `main` comes later, on the owner's word.

**Since 2026-12-21, about 16:00: code only** (owner instruction: they need the laptop). Nothing is
built, tested or run; what is unbuilt is listed in
`docs/__arch__/server-handoff.md`. At 16:15 the owner asked to merge everything into `main`
without a build, and to delete the other branches.

## Preparation

- [+] This checklist committed

## Backups (Q72 item 1, Q73 item 2)

- [-] (written, not built as a whole) The database in zip volumes of at most 4 GB, cut on logical boundaries, each complete on
      its own, with a manifest and SHA-256, from one consistent snapshot
- [-] The services' logs archived the same way, so they outlive Docker's rotation (Q72 item 5)
- [-] A restore from the volumes into a throwaway database, checked against the manifest: on
      demand and once a month, with the result told to the owner
- [-] `hdctl`, the HTTP contract and the bot say what a backup is now

The four above are written and merged; what was compiled and what was not is in the handoff.

## The bot (Q72 item 3, Q73 items 3 and 5)

- [+] 15 prompt presets as buttons, from a file read at run time
- [+] `/menu`: every action as buttons, grouped
- [+] The runbook, `server/docs/runbook.md`

## Verification

- [-] (the bot: yes, 945 tests; the backups: not reviewed in full, not built) Both deliveries reviewed; Rust and Python checks and Docker tests pass
- [-] Tried on the running stack: a backup, its restore check, the logs' archive
- [-] `cargo xtask gate`, full

## Completion

- [+] Documents and the handoff say what is true; checklist filled; report to the owner

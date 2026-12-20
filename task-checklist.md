# Task Checklist

**Task:** HomeDeck Server, second session of the 2026-12-20 task (the first one ended on usage
limits; its filled checklist is commit `4ad5215`). Bring the subagents' unreviewed work into
the branch, review and commit it; log the processes of the remaining services and mirror the
logging in Python; let the workers adapt to the machine; run the Docker tests and the gate.

**Date:** 2026-12-20, 18:34 to 19:15 -03:00, ended on usage limits again
**Branch:** `feat/server-foundation` (worked in the worktree branch
`claude/homedeck-server-patches-4ac589`, fast-forwarded from it and pushed back to it)

Owner instructions in force: Q71 in `docs/__arch__/open-questions.md` (building, running and
experimenting allowed; logging of every process is a standing goal; workers adapt to machines
with and without an NVIDIA card; cloud model APIs always connected, a `local_only` chat never
reaches one; subagents on Sonnet with strict review; Telegram on this machine untouched;
merging into `main` waits for a green gate and the owner's word).

## Preparation

- [+] The two carried-over patches applied in one checkout and checked byte-identical to the
      live copies they came from
- [+] This checklist committed (`e3d2740`)

## The carried-over work, reviewed and committed

- [+] Rust: services log their processes (`315f9c1`); review corrections made (rows dropped by
      a trim or rewrite, failed chats, postponed chats and weight refits visible again)
- [+] Found by the review and the Docker tests, fixed: nested processes overflowed the stack
      (`7ad1849`); a rewritten part left empty kept stale chat counters (`724a0fc`)
- [+] Rust: `clippy -D warnings` clean for the whole server workspace (`7cf141a`)
- [+] Rust: the server workspace formatted by rustfmt (`4746fc5`, 307 files)
- [+] Python: mechanical ruff changes committed apart (`7478426`), hand-made changes reviewed
      and committed per package; `ruff check`, `ruff format --check`, `pyright` (0 errors),
      `pytest` (1781 passed, 17 skipped) pass. Fixed on the way: vision's conftest switch
      skipped every package's Docker tests

## Logging (wider: the services not yet adopted)

- [-] agent: done by a subagent on branch `feat/server-logging-rest` (`67a3a5c`), NOT reviewed
- [-] control-api: done by the subagent on the same branch (`6eb3e52`), NOT reviewed, its
      Docker tests not run
- [-] server-tools partial (`e94c24a`, `tools.call` only); server-digest not started
- [-] Python mirror of `server_common::logging`: core done by a subagent on branch
      `feat/python-logging` (`002689d`), NOT reviewed; services not adopted yet

## Machine profiles in the workers

- [+] transcriber: threads from `server_common::machine` less two, turbo model by default
      (`82751a8`)
- [-] enricher: batch size and torch threads from the machine: not done
- [-] Python mirror of `machine` and of the privacy rule; callers of `privacy::check` degrading
      gracefully: not done. Four Docker tests fail until then (agent ×3, server-digest ×1:
      they assume a local model, and this machine has none)

## Verification

- [-] Docker tests: 192 of 198 pass; 2 failures fixed (`cf9a514` and the control-api disk
      check), 4 wait for the graceful degradation above
- [-] Images built and the stack started on this PC: needs the owner's answer on where the
      data and secrets folders live
- [-] `cargo xtask gate`, full: not run

## Completion

- [+] `server/docs/architecture.md` (Machines: the transcriber's sizing) updated
- [+] Checklist filled; report to the owner and a new handoff file written

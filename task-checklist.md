# Task Checklist

**Task:** HomeDeck Server, third session of the task begun on 2026-12-20 (the second one's
filled checklist is commit `a4e92d3`). Make the owner's requirements reachable for every
assistant, review and merge the two subagent branches, finish the logging in every service,
and let the services work on a machine without a local model.

**Date:** 2026-12-21, started 00:24 -03:00
**Branch:** `feat/server-foundation` (worked in the worktree branch
`claude/homedeck-server-patches-4ac589` and pushed to it)

Owner instructions in force: Q71, Q72 and Q73 in `docs/__arch__/open-questions.md`; the
standing ones are listed in `docs/__arch__/server-handoff.md`.

## Rules and state

- [ ] The shared rules (`.ai/`, `AGENTS.md`) lead to the server's rules and to Q72, Q73
- [ ] The handoff between sessions is a file in the repository (Q73, item 6)
- [ ] This checklist committed

## Logging

- [ ] `feat/server-logging-rest` reviewed, corrected and merged (agent, control-api, tools)
- [ ] server-tools: the search steps; server-digest: building and rewriting a digest
- [ ] `feat/python-logging` reviewed, corrected and merged (the Python mirror)
- [ ] bot, enricher, vision and linker start through it and log their processes
- [ ] The missing tests of the mirror: the trace through the bus and HTTP, received ids, the
      guard against the contract, settings, areas, the consumer summary

## Without a local model (Q71)

- [ ] The privacy check can be tested for both kinds of machine
- [ ] The agent and the digests leave `local_only` chats out and say so
- [ ] Python: `machine` and the privacy rule mirrored; enricher and vision skip and say so
- [ ] The enricher sizes its batch and threads from the machine

## Verification

- [ ] Rust: fmt, clippy, unit tests, Docker tests
- [ ] Python: ruff, format, pyright, pytest, Docker tests
- [ ] `cargo xtask gate`, full

## Completion

- [ ] `server/docs/logging.md`, `architecture.md` and the handoff say what is true
- [ ] Checklist filled; report to the owner

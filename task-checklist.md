# Task Checklist

**Task:** Write the HomeDeck Server codebase (the spec in `server/docs/SPEC.md`) as source
only: business logic and basic documentation, no tests, nothing compiled, no images built.
Intermediate commits are pushed to the task branch (owner instructions 2026-12-20: the
machine is short of memory; the owner compiles and fixes later; the lead reviews every
Sonnet 5.5 subagent hand-back strictly; work autonomously).

**Date:** 2026-12-20
**Branch:** `feat/server-foundation` (from `7e9d060`)

Rule deviations taken by owner instruction (recorded in `docs/__arch__/open-questions.md`):
no tests, no gate run, no compilation, pushes of an ungated branch. Merging into `main` still
waits for a green gate.

## Preparation

- [+] Branch and this checklist committed first
- [+] `new/` renamed to `server/`; root workspace excludes it; ignore rules for its outputs
- [+] Decisions recorded: the server track, its layout, the deviations from I1/D8/D11/I12 (Q70)
- [+] ROADMAP: a Server track (§17) with stages SV0–SV6

## Foundation (lead)

- [+] `server/Cargo.toml`: a separate workspace, shared dependency versions, lints
- [+] `contracts/`: the event envelope, every subject's payload schema, the HTTP contracts
- [+] `server-common`: config, secrets, envelope, subjects, bus, heartbeat, health, telemetry,
      shutdown, the GPU lock, the model-alias privacy policy
- [+] `server-db`: migrations for the whole schema, the pool, shared repositories
- [+] `knowledge-core`: text keys, hashes, SimHash, n-grams, language, periods, URLs, hot score
- [+] `deploy/`: compose profiles, Dockerfiles, NATS users, LiteLLM, Postgres init, examples
- [+] `server/README.md`, `server/docs/architecture.md`, `server/docs/conventions.md`

## Services (subagents, each reviewed by the lead)

- [+] collector and indexer
- [+] control-api (scheduler, wake-up, digests workflow) and `hdctl`
- [+] server-tools (search, tools, privacy) and agent (assistant loop, MCP, ask)
- [+] analytics and server-digest
- [+] transcriber
- [+] Python: common and bot
- [+] Python: enricher, vision, linker
- [+] The spec translated into English (`server/docs/SPEC.md`)

## Tests (owner instruction 2026-12-20: after the business logic, written but not run)

- [ ] Unit tests for the shared crates (server-common, server-db pure parts, knowledge-core)
- [ ] Unit tests for every service's pure logic (cron, sketches, mapping, rendering, scoring)
- [ ] Integration tests over testcontainers (Postgres, NATS) for repositories and consumers
- [ ] Python tests (pytest) for common, bot, enricher, vision, linker
- [ ] Coverage aimed at the maximum the code allows; gaps named in the report

## Verification (limited by owner instruction)

- [ ] Every hand-back read and reviewed against the spec and the contracts
- [+] Cross-service consistency pass: subjects, endpoints, binaries and packages, tables, ports

## Completion

- [ ] Intermediate commits pushed to `origin/feat/server-foundation`
- [ ] Checklist filled with `+`/`-`; final report (Russian)

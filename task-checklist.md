# Task Checklist

**Task:** HomeDeck Server, code only: write everything that is left (owner instruction
2026-12-21: "just write the code base, without running it; all of it"). The list is "What is
left to write" in `docs/__arch__/server-handoff.md`. (The previous filled checklist is commit
`1862480`.)

**Date:** 2026-12-21, started 16:30 -03:00
**Branch:** `feat/server-next`; parts are written on branches from it and merged after the
lead's review. Everything on it is **unbuilt**. `main` is not touched.

## Preparation

- [+] This checklist committed

## Reports and the disk watch: what was left

- [ ] (the control API's unit tests are merged; `hdctl`, Python and Docker tests left) Tests: figures, hysteresis, percentiles, morning, weekly, rendering, `hdctl`, schedules
- [ ] A test over the sources: neither the agent nor `server-tools` can reach a cleanup
- [ ] Documents: `logging.md`, the runbook's disk section, `contracts/http/`

## New code (Q73, with tests and documents each)

- [ ] (doctor half written on `feat/next-doctor`) `hdctl doctor` and the one-command check after an update
- [+] Ratings of the agent's answers
- [ ] The spending guard: daily token limits, a warning when the free chain is exhausted
- [ ] Container memory limits and the light mode
- [ ] Retention in one section of the settings
- [ ] A version and "what's new"; secret reminders; the export to Markdown
- [ ] The table of what works without what

## Contract gaps

- [+] `wait_seconds` in `CollectorReply::Login`, `CheckIssueWire.repaired`, `confirm`,
      `SearchHit.link_public`, a multimodal `ChatMessage` in Python, `deferred` in `/media`, the
      digest's heading, a repeated digest build; `CRISPASR_REF` pinned

## Storage in parts (Q72 item 4, second half)

- [+] The design, with what a container, the archive format and Postgres allow
- [ ] (step 1 of 8 merged) The code of the chosen design

## Completion

- [ ] Every delivery read by the lead; merged into `feat/server-next`; pushed
- [ ] The handoff lists what is unbuilt and where to look first; the desktop pointer updated
- [ ] Checklist filled with `+`/`-`; report to the owner (Russian)

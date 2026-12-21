# Task Checklist

**Task:** HomeDeck Server, code only (owner instruction 2026-12-21: write, do not build, test or
run anything; they will debug it themselves). Next of the owner's requirements: cleanup from the
bot (Q72 item 6), the system's reports on itself (Q73 items 1 and 11) and the disk watch (the
first half of Q72 item 4). Order inside each: business logic, then tests, then deployment and
documents. (The previous filled checklist is commit `68cd53c`.)

**Date:** 2026-12-21, started 15:55 -03:00
**Branch:** `feat/server-next`, from `main` (`68cd53c`). Everything on it is **unbuilt**.

## Preparation

- [+] This checklist committed

## Cleanup (Q72 item 6)

- [+] Logic: a plan of what goes and what stays, a one-time confirmation, the removal itself in
      a safe order, an audit record
- [+] Doors: HTTP contract, `hdctl cleanup`, buttons in the bot; never the agent or MCP
- [+] Tests written; documents

## Reports and the disk watch (Q73 items 1 and 11, Q72 items 4 and 5)

- [+] Logic: the morning report; daily figures of every process gathered from the logs; the
      weekly report on the project's evolution; a warning below 10 % of free space
- [+] Doors: schedules, HTTP contract, `hdctl`, the bot
- [-] Tests written; documents: not for the reports, see the handoff

## Completion

- [-] Both merged into `feat/server-next`; read by the lead only in part
- [+] The handoff lists what is unbuilt and where to look first; report to the owner

## Deliberately not in this task

- Storage continued on another disk in parts (the second half of Q72 item 4): the archive's
  format and what a container can see make it a design of its own.

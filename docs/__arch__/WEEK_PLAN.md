# The Telegram and Assistant Modules in Seven Days

The remaining work of `ROADMAP.md` §16 cut into seven parts, one per day, at the owner's
request of 2026-12-11. The order of the stages does not change: T1, T2, T5, T3, T4, T6.
The details of every part are in the guide, `NEW/HomeDeck-Telegram-Assistant-Guide.md` (deleted
from the tree on 2026-12-16; `git archive e2463be NEW` recovers it);
the sections are named below. The dates assume a start on 2026-12-12 and move with it.

**Already done:** T0, and days 1 to 4 (2026-12-12); days 5 and 6 apart from the owner's live
checks (2026-12-15); day 7 (2026-12-16) apart from the owner's move from ChatImport. The dates in the table below are the original plan, not when work happened.

| Day | Date | Part | Stage |
|---|---|---|---|
| 1 | 2026-12-12 | The archive, finished | T1 |
| 2 | 2026-12-13 | Index and search | T2 |
| 3 | 2026-12-14 | The Telegram module on the screen, with a demo archive | T2 |
| 4 | 2026-12-15 | The collector's engine | T5 |
| 5 | 2026-12-16 | Sign-in and collection in the application | T5 |
| 6 | 2026-12-17 | The assistant and its sandbox | T3 |
| 7 | 2026-12-18 | Knowledge base, media, the move, the end | T4, T6 |

## Day 1 — The archive, finished

Guide §6.8, §7.8–§7.11, §16.2.

- [x] `library` (`chats.toml`), `lock`, `root`, `media_files`
- [x] `trim`, `integrity`, `export` with the A1 fix
- [x] Rust tests over the golden sets `records`, `state`, `layout`, `trim`; tests of `ChatStore`

**Done when** every test named in §16.2 exists and passes.

## Day 2 — Index and search

Guide §9.2–§9.5, §13.1, §16.4.

- [x] `homedeck-knowledge`: schema, incremental indexer, reader
- [x] The query language and the periods
- [x] `homedeck knowledge search|context|reindex`
- [x] A measurement on an invented archive of a million messages

**Done when** search answers in under 300 ms (p95), and the index survives an append, a trim,
a rewritten month and a deleted folder.

## Day 3 — The Telegram module on the screen

Guide §11.3–§11.5, §12.1–§12.3, §16.7, §16.8.

- [x] Desktop commands and the indexer's thread
- [x] Slides: Overview, Search, Data, Settings (the archive folder)
- [x] The demo archive of invented messages
- [x] The Guide moves to `F1`; its first chapter on Telegram

**Done when** the module opens the demo archive and searches it, without Telegram and
without a key.

## Day 4 — The collector's engine

Guide §8, §11.1, §16.3; the spike's findings after Q69 in `open-questions.md`.

- [x] `homedeck-telegram`: the gateway, the session storage, a scripted gateway for tests
- [x] Workers: newest month, catch-up, live, old history; the router and the recheck
- [x] FloodWait, the disk guard, a supervisor that survives a panic of the library
- [x] `network isolation`, I1 and the read-only invariant I11 with its allowlist test

**Done when** every test on the scripted gateway passes. No test connects to Telegram.

## Day 5 — Sign-in and collection in the application

Guide §8.4, §8.12, §8.13, §11.6–§11.8, §12.3, §13.1.

- [x] The sign-in wizard, the Library slide, pause and state in the tray
- [x] `homedeck telegram` (`status`, `login`, `logout`, `dialogs`, `library`; `run` and the
      maintenance commands are not done, see `ROADMAP.md` T5)
- [ ] **Owner:** sign in and go through the live checklist in `open-questions.md`

**Done when** the owner's chat is collected, the program was restarted without a new code,
and nothing was marked as read.

## Day 6 — The assistant and its sandbox

Guide §10, §12.4, §12.6, §12.8, §16.5, §16.6.

- [x] Provider-neutral types; Anthropic and OpenAI-compatible providers with streaming
- [x] The demo provider that needs neither a key nor a network
- [x] Tools over the archive with masking, the agent loop, checked quotations
- [x] The Assistant module, the consent, the record of what was sent
- [ ] **Owner, when ready:** enter a provider key in the interface

**Done when** a whole conversation over the demo archive works without a key. *(Met on the demo
provider, 2026-12-15; the owner's live check of one cloud and one local profile is the open
box.)*

## Day 7 — Knowledge base, media, the move, the end

Guide §9.6–§9.11, §8.10, §14, §19.3.

- [x] Topics, threads, duplicates, statistics, notes, saved queries, marks, packs
- [x] Media downloads, off by default
- [x] Import of ChatImport's settings; MCP tools
- [x] README, CHANGELOG, overview (the installer is built by `cargo xtask package` as before)
- [x] `NEW/` and its `.prettierignore` line deleted
- [ ] **Owner:** the move of §14.5 of the guide, and the live checks of days 5 and 6

**Done when** the installed application does everything above.

## Every day ends the same way

The full gate is green, the day's work is in `main` and pushed, CI is green on three systems,
and the boxes here and the stage's `**Status.**` line in `ROADMAP.md` are filled.

## What can break the week

- **Days 4 to 7 are the heavy ones**; the guide rates the collector as the largest stage.
  A day that is not finished moves the next one; it does not skip its checks.
- **The assistant's plan limits** can stop the work inside a day.
- **The live check of day 5 needs the owner**, and Telegram may answer differently from what
  the library's sources suggest.

If time runs short, cut in this order: packs, media, MCP tools, statistics. The archive, the
search, the collector and the assistant are the product without them.

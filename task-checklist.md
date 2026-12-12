# Task Checklist

**Task:** Days 3 and 4 of `docs/__arch__/WEEK_PLAN.md`: the Telegram module on the screen with a
demo archive (the rest of T2), and the collector's engine (the first half of T5). Owner's
instruction of 2026-12-12, "the same way as days 1 and 2": tests, the full gate, merge into
`main`, push, delete every branch but `main`.

**Date:** 2026-12-12
**Branch:** `feat/telegram-module-and-collector`
**Specification:** `NEW/HomeDeck-Telegram-Assistant-Guide.md` §8, §11, §12.1-§12.3, §16.3, §16.7, §16.8
**Reference:** `NEW/chatradar-main` and `NEW/grammers-spike` (behaviour, never architecture)
**Team:** lead (review, merge, documents, gate); alpha (day 3), beta (day 4), each in a worktree

## Day 3 - the module on the screen

- [+] Archive settings, demo archive, desktop commands, the indexer's thread and its event
- [+] Slides: Overview, Search, Data, Settings; translations, mock, contract tests
- [+] The Guide on `F1`; its first chapter on Telegram
- [+] Seen working in the preview

## Day 4 - the collector's engine

- [+] Gateway trait, session storage, scripted gateway, the `grammers` implementation
- [+] Workers, router, recheck, FloodWait, disk guard, supervisor, service facade
- [+] Network isolation, I1, I11 with its allowlist test, rule modules
- [+] Every test named in §16.3 that belongs to the engine

Review findings, fixed: a half-cleared demo archive could never be made again; a new archive
waited for the old one's indexing; a short history page could mark messages as deleted; ids of
lost edits were forgotten before the write; module names overlapped the controls.

- [-] The `grammers` gateway has never run: that needs the owner's account (day 5)

## Completion

- [+] Reviewed and merged; overview, README, CHANGELOG, ROADMAP, WEEK_PLAN
- [+] Full gate green on Windows, Linux and macOS (CI run 49011242236, `256c8aa`)
- [+] Merged into `main` and pushed after that run
- [+] Every branch but `main` deleted

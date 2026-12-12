# Task Checklist

**Task:** Days 1 and 2 of `docs/__arch__/WEEK_PLAN.md`: the archive finished (T1), the index and
search (the first half of T2). Owner's instruction of 2026-12-12: both days in one go, with
tests and without errors, then merge into `main`, push, delete every branch but `main`.

**Date:** 2026-12-12
**Branch:** `feat/archive-and-search`
**Specification:** `NEW/HomeDeck-Telegram-Assistant-Guide.md` §6-§7, §9.2-§9.5, §13.1, §16.2, §16.4
**Reference:** `NEW/chatradar-main` (behaviour, never architecture)

## Day 1 - the archive

- [+] `library` with edits that keep comments, `lock`, `root`, `media_files`
- [+] `trim`, `integrity`, `export` (A1 fixed)
- [+] The golden sets `records`, `state`, `layout`, `trim` read by Rust tests; `ChatStore` tested
- [+] Every test named in §16.2 exists

## Day 2 - search

- [+] Index: schema, incremental indexer, one writer, readers
- [+] Query language and periods (Russian, English, Spanish)
- [+] `homedeck knowledge search|context|reindex`
- [+] A million invented messages, release build, this Windows machine: indexed in 197 s
      (526 MB), p95 of 42 searches 269 ms, the slowest 894 ms (a common phrase, first run;
      189 ms in the run before), a pass with one new message 16 ms
- [-] Comparing ten queries with ChatImport's own search by hand: there is no real archive on
      this machine
- [-] `topic:` and `lang:` answer "not available yet": topics are day 7 (T4), languages have no
      stage yet

## Completion

- [+] Full gate green, all 11 sections (2026-12-12T06:51:06Z, `adacdbb`)
- [+] Merged fast-forward into `main` and pushed; CI is read after the push
- [+] Every branch but `main` deleted, here and on GitHub

# Task Checklist

**Task:** Stages T0 and T1 of the Telegram and Assistant modules (Q69, `ROADMAP.md` §16):
decisions, golden fixtures, the `grammers` spike, then the archive format crate
`homedeck-chats`. The owner is away; the work runs without questions and each stage is
merged and pushed after a green gate.

**Date:** 2026-12-11
**Branches:** `docs/telegram-assistant-decisions` (T0), `feat/chats-archive-format` (T1, on top)
**Specification:** `NEW/HomeDeck-Telegram-Assistant-Guide.md` (§6, §7, §15, §16.2 for T1)
**Reference:** `NEW/chatradar-main` (behaviour, never architecture)
**Team:** lead (this checkout) and up to three seniors, each in its own worktree and branch

## T0

- [+] Orientation; guide read; owner's answers recorded as Q69
- [+] `ROADMAP.md` §16 with T0–T7 and the chosen order
- [+] `NEW/` out of Prettier's way, so the gate and CI can be green again
- [+] Golden fixtures (alpha, `test/chatimport-golden-fixtures`)
- [+] `grammers` spike without an account (beta, report only)
- [+] "ChatImport reference" in `.ai/project/14-legacy-reference.md`
- [+] Spike findings in `open-questions.md`; `**Status.**` under T0

## T1

**Stopped on the owner's instruction, 2026-12-11: finish the piece in hand, then stop.**
What is marked `-` was not begun unless a note says otherwise. All of it is on
`feat/chats-archive-format`; merged into `main` at the owner's request.

- [+] Skeleton: shared types (`Record`, `ChatState`, `UtcSeconds`, `ChatsError`), ISO 8601
      parsing in `homedeck-core`, dependencies with their reasons
- [+] Foundation: `fileio`, `record/read|write`, `layout` parts and folders, `state` load
      and save, `reader`
- [+] `textnorm` (with `slugify`) and `refs`, equal to ChatImport on every golden row but
      two kinds of input named in the tests
- [-] `library`, `lock`, `root`, `media_files`
- [+] `month_commit`, `recover`, `writer`, `store`; all 27 writer and 33 recovery scenarios
      leave the same bytes as ChatImport, and a crash at every step of a rewrite recovers
- [-] `ChatStore` has no test of its own yet
- [-] `trim`, `integrity`, `export` (with the A1 fix); the `trim` golden set waits for them
- [-] Golden sets `records`, `state` and the rest of `layout` are not read by a Rust test
      yet; the smaller `tests/fixtures/foundation/` covers these modules until then
- [+] The format described in `docs/architecture/`; overview, map, README link

## Completion

- [-] Full gate: not run to the end on this state. The owner asked for the merge and the
      push without checks (2026-12-11)
- [+] Merged into `main` and pushed on that instruction, with T1 unfinished
- [+] The remaining work cut into seven days: `docs/__arch__/WEEK_PLAN.md`
- [-] `**Status.**` under T1: only when the stage is done

## To go on

1. `library` (`library.py`, `toml_edit.py`), `lock`, `root` (`setroot.py`), `media_files`.
   Errors must show a chat reference through `refs::display_ref`, never an invite hash.
2. `trim`, `integrity`, `export`, then the golden sets above.
3. The full gate, merge, push, CI; then T2 in `ROADMAP.md` §16.
4. `NEW/` (guide, ChatImport sources, spike) and its `.prettierignore` line stay until T6.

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
- [ ] Golden fixtures (alpha, `test/chatimport-golden-fixtures`)
- [ ] `grammers` spike without an account (beta, report only)
- [ ] "ChatImport reference" in `.ai/project/14-legacy-reference.md`
- [ ] Spike findings in `open-questions.md`; `**Status.**` under T0

## T1

- [+] Skeleton: shared types (`Record`, `ChatState`, `UtcSeconds`, `ChatsError`), ISO 8601
      parsing in `homedeck-core`, dependencies with their reasons
- [ ] Foundation (gamma, `feat/chats-foundation`): `fileio`, `record/read|write`, `layout`
      parts and folders, `state` load and save, `reader`
- [ ] `textnorm`, `slugify`, `refs`, `library`, `lock`, `root`, `media_files`
- [ ] `month_commit`, `recover`, `writer`, `store`
- [ ] `trim`, `integrity`, `export` (with the A1 fix)
- [ ] Every test of the guide's §16.2 by name; golden tests against the fixtures
- [ ] The format described in `docs/architecture/`; overview, map, README link

## Completion

- [ ] Full gate green; merged fast-forward into `main`, pushed; CI green on three systems
- [ ] `**Status.**` under T1

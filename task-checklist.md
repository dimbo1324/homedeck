# Task Checklist

**Task:** Stage T0 of the Telegram and Assistant modules (Q69, `ROADMAP.md` §16):
decisions, golden fixtures from ChatImport, and the `grammers` spike. The owner is away;
the work runs without questions and each stage is pushed after a green gate.

**Date:** 2026-12-11
**Branch:** `docs/telegram-assistant-decisions`
**Specification:** `NEW/HomeDeck-Telegram-Assistant-Guide.md` (read §5–§8, §15, §16 per stage)
**Reference:** `NEW/chatradar-main` (behaviour, never architecture)

## Preparation

- [ ] Orientation; guide read; owner's answers recorded as Q69
- [ ] `ROADMAP.md` §16 with T0–T7 and the chosen order
- [ ] `NEW/` out of Prettier's way, so the gate and CI can be green again
- [ ] Checklist committed before the main work

## Implementation

- [ ] Golden fixture generator in `tests/golden/chatimport/`, run on ChatImport's own code,
      invented data only; fixtures in `crates/homedeck-chats/tests/fixtures/chatimport/`
- [ ] `grammers` spike outside the repository, no sign-in and no connection: licences,
      `libsql`, `Send`, iteration bounds, session storage, FloodWait shape
- [ ] "ChatImport reference" in `.ai/project/14-legacy-reference.md`

## Verification

- [ ] Fixtures reproduce byte for byte on a second run
- [ ] Full gate green; CI green on three systems

## Completion

- [ ] Spike findings in `open-questions.md`, with what only a live account can settle
- [ ] `**Status.**` line under T0
- [ ] Fast-forward merge into `main`, pushed

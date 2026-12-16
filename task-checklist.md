# Task Checklist

**Task:** Finish the Telegram and Assistant modules (ROADMAP §16: the rest of T5, T3, T4, T6)
as far as the code can go without the owner's account and keys; then an audit of the Telegram
part (dead code, duplicated logic, magic numbers, safety, readability), the full gate, a
fast-forward merge into `main` and a push (owner instruction 2026-12-15: work autonomously,
one Sonnet subagent at effort high, every hand-back reviewed by the lead).

**Date:** 2026-12-15 to 2026-12-16
**Branch:** `feat/telegram-complete` (from `3c7abc2`)

## Preparation

- [+] Orientation: ROADMAP §16, WEEK_PLAN, the guide (`NEW/`), open questions, last checklist
- [+] Branch and this checklist committed first (`f16d667`)

## Implementation — T5 (the collector), what is left

- [+] `homedeck telegram run [--once] [--chat]` with a graceful Ctrl-C on every OS
- [+] `homedeck telegram recheck | trim | backfill --deeper | check [--repair] | export-json`
- [+] Library slide: pick a chat from the account's dialogs; resolution status per entry

## Implementation — T3 (the assistant), what is left

- [+] MCP: the read-only Telegram tools over `KnowledgeToolBox` (guide §13.2)
- [+] Pseudonyms such as `u3 (Ana)` shown on screen, never sent to a provider

## Implementation — T4 (the knowledge base)

- [+] Index: threads, duplicates, statistics, topics (`topics.toml`), `topic:` and `is:` filters
- [+] `knowledge.sqlite`: notes, sources, saved queries, labels, forward-only migrations
- [+] Packs: create, move out (floor raised), export, import (safe), verify, mount, merge back
- [+] Tools: `get_thread`, `message_stats`, `search_notes`, `save_note_draft` (draft only)
- [+] Front ends: `homedeck knowledge packs|notes`, desktop commands, the Knowledge slide,
      packs on the Data slide, "Save to knowledge" in the assistant
- [-] Labels ("useful / noise") have storage and an API but no screen yet; notes are not
      written into a pack as `notes/*.md`; pack indexes carry no topics (all named in ROADMAP T4)

## Implementation — T6 (media and the move)

- [+] Media settings reachable from the Telegram module (off by default)
- [+] Import of ChatImport's settings with a preview (desktop and `homedeck telegram import-chatimport`)
- [+] README (the move from ChatImport), CHANGELOG, overview, ROADMAP, WEEK_PLAN
- [+] `NEW/` and its `.prettierignore` line deleted at the end

## Audit of the Telegram part

- [ ] Unused code removed; duplicated business logic extracted and reused
- [ ] Magic numbers and strings replaced by named constants or settings
- [ ] Safety and readability pass over `homedeck-telegram`, `homedeck-chats`,
      `homedeck-knowledge`, `homedeck-assistant`, the desktop commands and the UI modules

## Verification

- [+] Every subagent hand-back reviewed by the lead before it was merged (T4 A, B, C)
- [ ] `cargo xtask gate` green (GitHub CI is out of free minutes: the local gate is the check)
- [+] One million messages: p95 of a search 109.7 ms (goal 300 ms), a pass with one new message 14 ms
- [+] The new screens checked in a browser against the mock backend; no console errors
- [-] The owner's live checks stay open: no Telegram account and no provider key were used

## Completion

- [ ] Fast-forward merge into `main`, push to `origin/main`
- [ ] Final report (Russian)

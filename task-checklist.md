# Task Checklist

**Task:** Day 5 of the Telegram week — sign-in and collection inside the application
(ROADMAP §16 T5): the sign-in wizard, the Library slide, pause and state in the tray,
`api_hash` in the OS credential store, `homedeck telegram`, and the owner's live check.

**Date:** 2026-12-15
**Branch:** `feat/telegram-sign-in`

## Preparation

- [+] Orientation: `main` clean, previous checklist closed, T5 progress and guide §8.4,
      §8.12, §8.13, §11.6–§11.8, §12.3, §13.1, §16.3 read
- [+] Branch `feat/telegram-sign-in` from up-to-date `main`; checklist committed first

## Implementation

- [ ] `homedeck-telegram`: `api_hash` stored and read only through the OS credential store
- [ ] Desktop: `TelegramHost` in `AppState` — one running service, its snapshot, its events
- [ ] Desktop commands: status, settings, sign-in (phone, code, password), logout,
      start/stop collection, pause/resume, library list/add/enable/disable
- [ ] Tray: pause and resume, a tooltip that says what the collector is doing
- [ ] Exit: the collector is stopped and its archive lock released before the process ends
- [ ] Library slide and the sign-in wizard (no password stored, no code logged)
- [ ] `homedeck telegram`: `status`, `login`, `logout`, `dialogs`, `library`
- [ ] No test touches Telegram; the scripted gateway remains the only one tests use

## Verification

- [ ] Unit tests for the credential store, the host state machine and the library edits
- [ ] UI contract tests for the new client calls and the mock backend
- [ ] `cargo xtask gate` green

## Completion

- [ ] `ROADMAP.md` §16 T5 progress, `WEEK_PLAN.md` day 5 boxes, `overview.md`, `README.md`
- [ ] Checklist filled `+`/`-`; final report in Russian

# Task Checklist

**Task:** Day 5 of the Telegram week — sign-in and collection inside the application
(ROADMAP §16 T5): the sign-in wizard, the Library slide, pause and state in the tray,
`api_hash` in the OS credential store, `homedeck telegram`, and the owner's live check.
Started by another session on `feat/telegram-sign-in` (uncommitted), taken over, reviewed
and finished by the lead on `feat/telegram-collector-app`.

**Date:** 2026-12-15
**Branch:** `feat/telegram-collector-app` (from `feat/telegram-sign-in`)

## Preparation

- [+] Orientation: `main` clean, previous checklist closed, T5 progress and guide §8.4,
      §8.12, §8.13, §11.6–§11.8, §12.3, §13.1, §16.3 read
- [+] Branch from up-to-date `main`; checklist committed first (`409a8d7`)

## Implementation

- [+] `homedeck-telegram`: `api_hash` stored and read only through the OS credential store
- [+] Desktop: `TelegramHost` in `AppState` — one running service, its snapshot, its events;
      a command no longer holds the host's lock while the engine waits on the network
- [+] Desktop commands: status (a stopped collector says whether keys are missing), settings,
      sign-in (phone, code, password), sign-out (works offline: the local session is always
      erased), start/stop collection, pause/resume, library list/add/enable/disable/remove
- [+] Tray: pause and resume, enabled only when they apply; a tooltip naming the state and
      the number of chats
- [+] Exit: the collector is stopped in `shutdown::release` (window, `RunEvent::Exit`, signals)
- [+] Library slide and the sign-in wizard (no password stored, no code logged); every form
      label tied to its input
- [-] `homedeck telegram`: `status`, `login`, `logout`, `dialogs`, `library` done; `run`,
      `recheck`, `trim`, `backfill`, `check`, `export-json` of the guide's §13.1 not done
      (`run` needs a graceful Ctrl-C on Windows, which the CLI has no handler for)
- [-] Library slide: the dialog picker and per-entry resolution status (guide §12.3) not done
- [+] No test touches Telegram; the scripted gateway remains the only one tests use

## Verification

- [+] Unit tests for the credential store, the host, the tray texts, the library removal,
      the CLI's library, status and archive choice, the error codes
- [+] UI contract tests for the new client calls and the mock backend; the module's tests
      updated for a module that now signs in (Library slide, account keys)
- [+] `cargo xtask gate` green

## Completion

- [+] `ROADMAP.md` §16 T5 progress, `WEEK_PLAN.md` day 5 boxes, `overview.md`, `README.md`,
      `CHANGELOG.md`
- [-] The owner's live check (`open-questions.md`, after Q69) — the owner's, not done yet
- [+] Checklist filled `+`/`-`; final report in Russian

# Task Checklist

**Task:** Bring the owner's standalone transcription tool (Python over CrispASR, outside
this repository) into homedeck as its own module: transcribe MP3/MP4 (and the other
formats the tool reads) of any length into Markdown, text, PDF and JSON, one file or a
whole folder, one to ten at a time; a console with live stages, progress and machine
load; and updates of the engine and models from the desktop, on a button.

**Date:** 2026-12-10
**Branch:** `feat/transcription-module`

Owner decisions 2026-12-10 (recorded in `docs/__arch__/open-questions.md`): a separate
crate may reach the network for these updates only, on a button; a three-layer model
catalog (built in, remote from this repository, local); the module keeps its own dark
green-and-indigo style with grain; code for all three OSes, run for real on Windows; the
existing tools folder is reused; 1–10 parallel jobs with a memory forecast, no hard cap;
MP3/MP4/M4A/WAV/MKV, subfolders included by default; one language per run with a
per-file override; `homedeck transcribe` in the CLI; a refusal past the WAV limit;
keep-awake and GPU load in `homedeck-system`.

## Preparation

- [+] Orientation; both projects studied; palette taken from the presentation video
      (near-black green `#0c1011`, mint `#36eea0`, deep indigo `#14204d`/`#111b45`,
      periwinkle `#699ef7`)
- [+] Decisions recorded (Q68); checklist committed before the main work
- [+] Contract: public types of both crates and the IPC/TypeScript types, committed

## Implementation

- [+] `homedeck-transcribe`: catalog layers, tool discovery, media, CrispASR command
      (explicit local paths only, never its own downloads), transcript, Markdown, text,
      HTML/PDF, output layout, input discovery, parallel runner with cancellation,
      progress and ETA, model comparison, resource monitor; keep-awake for a run
- [+] `homedeck-transcribe-updates`: check and apply engine/model/catalog updates over
      HTTPS to an allowlist of hosts, resumable downloads with retries, SHA-256
      verification, versioned install with a smoke test, rollback, speech-recognition news
- [+] `network isolation` gate step admits the second network crate; I1 amended
- [+] `homedeck-system`: keep-awake guard per OS; host CPU and memory; GPU load on Windows
- [+] Tauri commands and events; `homedeck transcribe run|status|updates|rollback`
- [+] Frontend module "Transcription": files and settings, console, result, components
      and updates; own dark palette in both themes and grain; English and Russian; Guide
      section and hints; in-app consent version 4, installer consent updated

## Verification

- [+] Unit tests in every new part; frontend tests (383); Russian-interface test green
- [-] A real transcription on this machine: through the CLI, yes — a Cyrillic folder of
      three recordings with a subfolder, two at a time, 3/3 in 53 s, every document
      written, `work/` left empty; a real cancel stopped the engine 0.7 s after the token.
      Through the desktop commands with the real engine: see below. The real window
      (Tauri) was not driven: the module was checked in the browser preview over the mock
      backend, both languages and both themes
- [+] A real update check against GitHub and Hugging Face: engine 0.8.58 up to date,
      models up to date once retries were added (Hugging Face dropped connections),
      speech-recognition news listed; the remote catalog answers 404 until `main` has it
- [+] `cargo xtask gate` full and green — in the completion round below (11/11,
      2026-12-10T22:14:42Z, on `feb0482`)
- [+] Code review of the whole diff — in the completion round below

## Completion

- [+] `ROADMAP.md`, `overview.md`, `invariants.md`, README, CHANGELOG, `.ai` modules
      (project map, domain rules, repository map) updated; `AGENTS.md` regenerated
- [+] Checklist filled; final report — in the completion round below
- [+] Merged into `main` fast-forward and pushed — in the completion round below

## Completion round (second session, 2026-12-10)

Owner instruction 2026-12-10, evening: finish the module autonomously, cover it with
tests, make sure nothing is broken, merge into `main` and push; then delete every branch
but `main`, local and remote, losing nothing — each branch's changes must be in `main`.

- [+] The review fixes left uncommitted by the first session committed, by concern (six
      commits, `5829d04`..`dc252e1`)
- [+] Every working branch checked against this one: the four subagent branches' commits
      are all patch-equivalent to commits here; the `worktree-agent-*` and `claude/*`
      branches carried nothing beyond `main`; Dependabot's GitHub Actions update (PR #10)
      cherry-picked as `45549d0`
- [-] Baseline: `cargo xtask gate` on `b35fd01` — 10/11; the frontend section failed with
      8 timing failures (Disk, Inventory, System and one Transcription test) while four
      subagents were compiling on the same machine; alone it passed 383/383. The
      Transcription whole-run test was racy (the mock run could finish before the console
      was checked) and was fixed; the older modules' tests passed every later run
- [+] More tests: about 560 new — `homedeck-transcribe` 147 → 381, `-updates` 72 → 181,
      `homedeck-system`, desktop commands and IPC contract, CLI (unit and end to end),
      `xtask` network isolation, frontend 383 → 523. Bugs they found, fixed: a panic on a
      malformed `ffprobe` answer, an overflow on speaker `u32::MAX`, a comparison accepting
      a non-object engine result, the Linux keep-awake `tail` outliving its guard
- [+] Independent review of the whole module diff: no blocker. Fixed: a quit mid-run and a
      Unix Ctrl-C in the CLI orphaned the engine; a check could overwrite an install made
      meanwhile; downloads had no size cap; a reinstall with an unwritable state lost the
      engine; stale `work/` folders were never swept; a relative tools folder; `kill`
      without `--`; an unbounded line; unpacking ignored cancellation; the remote
      catalog's engine section made the whole catalog unusable for older installs; doc
      drift. Recorded, not done: a `.zip` engine archive is unpacked without a
      cancellation check (bounded by size limits); the smoke test (≤ 2 × 20 s) and a
      desktop update check cannot be cancelled; Markdown output does not escape a phrase
      starting with `#` (legacy behaviour)
- [+] `cargo xtask gate` full and green on the final state: 11/11 at 2026-12-10T22:14:42Z
      on `feb0482` (Rust 3287 passed, 10 ignored; frontend 523 passed)
- [+] Merged into `main` fast-forward and pushed: `536116b..62a9cdb` at
      2026-12-10T22:23Z; this checklist follows as one more fast-forward
- [-] Working branches and their worktrees deleted, after a last containment check (every
      branch: no commit whose patch is missing from `main`). Done: the remote Dependabot
      branch (its update is `45549d0`; PR #10 closes with it), so `origin` has `main` only;
      locally the eleven branches already contained in `main` (`git branch -d`), and this
      session's own branch after this commit; nine worktrees unregistered. Not done, for
      the owner: seven local branches whose commits reached `main` as cherry-picks
      (`feat/transcribe-crate`, `feat/transcribe-ui`, `feat/transcribe-updates`,
      `test/transcribe-crate`, `test/transcribe-integration`, `test/transcribe-ui`,
      `test/transcribe-updates`) need `git branch -D`, which `.claude/settings.json`
      denies to assistants; and three unregistered worktree folders under
      `.claude/worktrees/` (`agent-a14729c6c39f91ce0`, `agent-af03601e72c5b011b`,
      `homedeck-transcription-module-961da7`: clean copies plus `node_modules`/`target`)
      that `git worktree remove` could not delete over pnpm's long paths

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
- [ ] `cargo xtask gate` full and green
- [ ] Code review of the whole diff

## Completion

- [+] `ROADMAP.md`, `overview.md`, `invariants.md`, README, CHANGELOG, `.ai` modules
      (project map, domain rules, repository map) updated; `AGENTS.md` regenerated
- [ ] Checklist filled; final report
- [ ] Merged into `main` fast-forward and pushed (owner instruction 2026-12-10)

## Completion round (second session, 2026-12-10)

Owner instruction 2026-12-10, evening: finish the module autonomously, cover it with
tests, make sure nothing is broken, merge into `main` and push; then delete every branch
but `main`, local and remote, losing nothing — each branch's changes must be in `main`.

- [ ] The review fixes left uncommitted by the first session committed, by concern
- [ ] Every working branch checked against this one: the four subagent branches and the
      empty `worktree-agent-*` and `claude/*` branches; Dependabot's pending
      GitHub Actions update brought over rather than lost
- [ ] Baseline: `cargo xtask gate` on the committed state
- [ ] More tests: `homedeck-transcribe`, `homedeck-transcribe-updates`, the
      `homedeck-system` additions, desktop commands and CLI, the frontend module
- [ ] Independent review of the whole module diff; findings fixed or recorded
- [ ] `cargo xtask gate` full and green on the final state
- [ ] Merged into `main` fast-forward and pushed
- [ ] Working branches and their worktrees deleted, local and remote, after a last
      containment check

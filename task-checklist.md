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

- [ ] Orientation; both projects studied; palette taken from the presentation video
- [ ] Decisions recorded; checklist committed before the main work
- [ ] Contract: public types of both crates and the IPC/TypeScript types, committed

## Implementation

- [ ] `homedeck-transcribe`: catalog layers, tool discovery, media, CrispASR command
      (explicit local paths only, never its own downloads), transcript, Markdown, text,
      HTML/PDF, output layout, input discovery, parallel runner with cancellation,
      progress and ETA, model comparison, resource monitor
- [ ] `homedeck-transcribe-updates`: check and apply engine/model/catalog updates over
      HTTPS to an allowlist of hosts, resumable downloads, SHA-256 verification, versioned
      install with a smoke test, rollback
- [ ] `network isolation` gate step admits the second network crate; I1 amended
- [ ] `homedeck-system`: keep-awake guard per OS; GPU load on Windows
- [ ] Tauri commands and events; `homedeck transcribe` CLI command
- [ ] Frontend module "Transcription": files and settings, console, result, components
      and updates; own palette and grain; English and Russian; Guide section and hints

## Verification

- [ ] Unit tests in every new part; frontend tests; Russian-interface test still green
- [ ] A real transcription on this machine through the desktop commands (one file and a
      folder, parallel), and through the CLI
- [ ] A real update check against GitHub and Hugging Face
- [ ] `cargo xtask gate` full and green
- [ ] Code review of the whole diff

## Completion

- [ ] `ROADMAP.md`, `overview.md`, `invariants.md`, README, CHANGELOG, `.ai` modules
      (repository map) updated; `AGENTS.md` regenerated
- [ ] Checklist filled; final report

# Task Checklist

**Task:** Transcription quality controls (owner request 2026-12-10): a speech-detection
(VAD) switch with a sensitivity choice, against dropped passages; an optional audio
clean-up through ffmpeg before recognition, for quiet dialogue; a hint in the interface
on choosing the audio track and comparing models for films; a light variant of the
module's look (asked for mid-task). Then a fresh installer.

**Date:** 2026-12-10
**Branch:** `feat/transcribe-speech-and-cleanup`

## Preparation

- [+] Orientation; the installed engine's `--help` read for the real VAD flags (0.8.58:
      `--vad`, `-vt`, `-vspd`, `-vsd`, `-vp`; without `--vad` it cuts fixed 30 s chunks
      with a 3 s overlap)
- [+] Checklist committed before the main work

## Implementation

- [+] Core: speech detection `off | sensitive | standard | strict`; `standard` passes
      exactly the arguments of before
- [+] Core: optional clean-up filter chain on extraction, for runs and comparisons
- [+] Settings and options carry both, backward compatible with saved settings
- [+] CLI flags; desktop commands and TypeScript types
- [+] Interface: the two controls and the hint on tracks and model comparison
- [+] Light variant of the module's look, checked in the browser preview in both themes

## Verification

- [+] Tests: engine arguments per level, extraction with and without clean-up, settings
      round trip and old files, CLI parsing, UI controls
- [+] Real engine run on Windows in every detection mode, flags confirmed in the logs
- [+] Full gate green

## Completion

- [+] Docs: overview, roadmap status, changelog
- [+] Fast-forward merge into `main`
- [+] Installer built with `cargo xtask package`
- [-] Push to `origin/main`: not asked for in this task; left for the owner

## Notes

- Gate 11/11 green on `0debb7c` at 2026-12-11T02:26:58Z.
- The real run used a synthesised English sample: every mode gave the full text, so how
  much `sensitive` and the clean-up help on real dropped passages is still to be seen on
  the owner's recordings.
- Clean-up does not separate music from voices; ffmpeg's stock filters cannot.

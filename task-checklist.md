# Task Checklist

**Task:** Day 6 of the Telegram week — the assistant (ROADMAP §16 T3): provider-neutral chat
types, Anthropic and OpenAI-compatible providers with tools and streaming, the demo provider,
tools over the archive with the privacy pipeline, the agent loop, the Assistant module,
consent version 5, `homedeck assistant`.

**Date:** 2026-12-15
**Branch:** `feat/assistant` (from `670e3e7`, the day 5 tip)

## Preparation

- [+] Orientation: ROADMAP §16, WEEK_PLAN day 6, guide §10, §12.4, §12.6, §12.8, §16.5, §16.6,
      appendices C, E, F.2, G read; `homedeck-ai`, `homedeck-ai-api`, `homedeck-knowledge` read
- [+] Branch `feat/assistant` from `670e3e7`; checklist committed first

## Implementation

- [+] `homedeck-ai`: neutral chat types, `ChatProvider`, `ToolBox`, provider profiles, new errors
- [+] `homedeck-ai-api`: SSE parser, transport (hosts, retries, cancel), OpenAI-compatible and
      Anthropic chat providers, keys per profile
- [+] `homedeck-knowledge::tools`: `KnowledgeToolBox` with the privacy pipeline (four tools:
      `list_sources`, `resolve_period`, `search_messages`, `get_context`)
- [+] `homedeck-assistant`: settings, store, sent log, agent loop, citations, compaction,
      no-tools mode, demo provider
- [+] Gate and docs know the new crate (I1 unchanged: the crate is offline; no gate change needed)
- [+] CLI: `homedeck assistant ask|profiles`, `homedeck key --profile`
- [+] Desktop: commands and events for the assistant
- [+] UI: Assistant module (Chat, Models), safe rendering, citation chips, i18n en/ru, Guide
- [-] UI: the Knowledge slide, "Save to knowledge", `u3 (Ana)` names on screen (T4 / not done)
- [+] Consent version 5

## Verification

- [+] Tests from guide section 16.5 and 16.6 on fakes and a loopback test server
- [+] The privacy test: no request body holds a fixture name, phone, e-mail or secret
- [-] A live check of one cloud and one local profile (the owner's; no real provider was called)
- [+] `cargo xtask gate` green after the rebase onto `a308c1f` (see the report)

## Completion

- [+] ROADMAP T3 progress note (no Status line: owner live check and MCP are open), WEEK_PLAN day 6,
      overview, README, CHANGELOG, repository map, rules changelog, AGENTS.md regenerated
- [+] Final report (Russian)

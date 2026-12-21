# homedeck — working notes for Claude Code

This file is the Claude Code entry point. All rules live in shared modules under `.ai/`
— the single source of truth for every AI assistant in this repo. Codex reads the same
modules through the generated `AGENTS.md`; never edit that file by hand (edit a module,
then run `cargo xtask sync-agents`).

Later modules override earlier ones; an explicit owner instruction in the current
conversation overrides everything.

## Starting a fresh session

This project is built almost entirely by AI agents, so sessions often begin with no
context. Before any work, run the **orientation ritual** from
`@.ai/project/13-progress-tracking.md`: git status and log → `docs/__arch__/ROADMAP.md` (the first
stage without a `**Status.**` line is next) → `docs/architecture/overview.md` →
`task-checklist.md` → `docs/__arch__/open-questions.md`.

The product intent is described in full in `docs/__arch__/BLUEPRINT.md`. The legacy Python
implementation was removed from the tree on 2026-11-29 and lives in git history (recovery:
`@.ai/project/14-legacy-reference.md`); it serves as the behavioral reference.

**Routine jobs go through the script orchestrator**, not hand-assembled commands:
`python dev_tools_scripts_runner.py list` prints the catalog, `... <name>` runs one.
It is cross-platform and it is the same door humans and agents use, so a workflow that
changed is visible to everyone at once. Details, and the standing duty to keep the
scripts current, are in `@.ai/project/11-commands.md`.

The rules themselves are meant to evolve: see `@.ai/universal/08-rules-evolution.md`
for when and how to change them, and `.ai/CHANGELOG.md` for what changed so far.

## Universal rules (portable to any project)

- @.ai/universal/01-workflow.md
- @.ai/universal/02-task-checklist.md
- @.ai/universal/03-scope-and-code-style.md
- @.ai/universal/04-architecture-boundaries.md
- @.ai/universal/05-security-and-secrets.md
- @.ai/universal/06-quality-and-testing.md
- @.ai/universal/07-multi-assistant.md
- @.ai/universal/08-rules-evolution.md
- @.ai/universal/09-time-and-timestamps.md

## Project rules (homedeck)

- @.ai/project/10-project-map.md
- @.ai/project/11-commands.md
- @.ai/project/12-domain-rules.md
- @.ai/project/13-progress-tracking.md
- @.ai/project/14-legacy-reference.md
- @.ai/project/15-command-reference.md
- @.ai/project/16-repository-map.md

## Claude Code workspace

- `.claude/settings.json` — permission allow and deny lists.
- `.claude/agents/` — project subagents (`homedeck-*`) for delegated work; mirrors
  `.codex/agents/` one-to-one.
- **Team structure** (owner decision 2026-11-29): the main session is the tech lead and
  team lead on **Claude Opus 5.6, effort `high`** (chosen in the app's model picker). It
  delegates implementation to senior-plus subagents — `homedeck-senior-alpha` and
  `homedeck-senior-beta`, and up to five with `-gamma`, `-delta`, `-epsilon` (owner, 2026-11-29) — on **Claude Sonnet 5.6, effort `medium`** — pinned by `model:`
  and `effort:` in their frontmatter, and passed explicitly when the lead starts them. A
  subagent takes one task, reports, is reviewed by the lead, and only then gets the next;
  the lead merges, runs the full gate, and alone decides what reaches `main`.
- `.claude/skills/` — reusable workflows (`stage-episode`, `legacy-lookup`,
  `code-review`, `ci-fix`, `project-maintenance`, `rules-evolution`); mirrors
  `.codex/skills/`.

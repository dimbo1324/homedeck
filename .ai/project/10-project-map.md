# Project: homedeck

Formerly codepack (renamed 2026-11-29, owner decision).

A cross-platform desktop application that turns a source folder into a **clean, safe
snapshot**: an archive plus a set of reports fit to hand to an AI assistant **and to a
human** (developer, team, junior, or a non-programmer technical stakeholder).

The core value is **preventing secret leakage** when a project is shared outward. This
is not an archiver and not a README generator: the product is about safe context
handoff with local-only analysis.

## Repository map

Crates, desktop modules and tooling areas: `16-repository-map.md`. Work in `server/` also
obeys `server/docs/conventions.md` (owner requirements Q72, Q73).

## Internal vs external documents

Owner decisions 2026-07-30 (the split) and 2026-11-28 (all English). A document belongs
to exactly one audience.

**Internal — everything in `docs/__arch__/`.** For whoever builds this: `BLUEPRINT.md`
(the specification), `ROADMAP.md` (the plan and what is done), `open-questions.md` (owner
decisions), `server-handoff.md` (the server's state). The legacy implementation is no longer in the tree: it lives in git history
(`.ai/project/14-legacy-reference.md`). No external document links to them; rule modules and code comments may.

**External.** For whoever picks the product up: `README.md`, `CHANGELOG.md`,
`docs/architecture/overview.md`, `docs/architecture/invariants.md`. `README.md` is the
hub — it links every external document and no internal one.

## Language policy

- **Every file in the repository is English** (owner decision 2026-11-28): documents
  internal and external, `.ai/`, `.claude/`, `.codex/`, `CLAUDE.md`, `AGENTS.md`,
  `task-checklist.md`, code, comments, commit messages, test names. A `**Status.**` line
  in `ROADMAP.md` is English too.
- Localized UI strings and contract strings live in code, not in documents.
- **Reports to the owner in chat are Russian.**

## Documentation policy

- `docs/__arch__/BLUEPRINT.md` is the product specification; it changes only when the
  product intent changes, and only by owner agreement.
- `docs/__arch__/ROADMAP.md` is the plan and progress record; update it when a stage
  completes.
- The no-new-docs rule's exception (`03-scope-and-code-style.md`) names
  `docs/architecture/`, `README.md`, `CHANGELOG.md` and `ROADMAP.md`.

## Product guardrails

- **Privacy is absolute.** Analysis is local. Only `homedeck-ai-api`,
  `homedeck-transcribe-updates` and `homedeck-telegram` reach the network, from the front
  ends, on an explicit user action (I1, Q68, Q69).
- **Telegram is read-only.** The collector never sends, edits, deletes, joins or marks as
  read (I11).
- **A note is written only by the person.** The assistant proposes, never saves; an outside
  agent over MCP cannot even propose (I12).
- **The source is immutable.** Export never writes into the source project folder.
- **Bytes stay.** Byte-based size reporting is preserved everywhere it existed; tokens
  are an addition, never a replacement (owner decision).
- **Parity before novelty.** Within a stage, reproduce the legacy behavior first, then
  add new capability.
- **Stage order is binding** (`docs/__arch__/ROADMAP.md` §1, S0→S14). Skipping ahead
  requires an owner decision recorded in `docs/__arch__/open-questions.md`.
- **Artifact formats are backward compatible**; changing one requires bumping
  `schema_version`.

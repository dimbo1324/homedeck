# Invariants: what must never break

> This registry is binding. Breaking an invariant is a defect, not a trade-off.
> Only the owner can change one, and that decision is recorded — with its date and
> reasoning — in the project's decision log.

## I1. Privacy is absolute

All analysis runs locally. No crate reaches the network. There are three exceptions, each
started only by an explicit user action: the stage S13 integration (`homedeck-ai-api`), the
updates of the Transcription module's engine, models and catalog
(`homedeck-transcribe-updates`, owner decision 2026-12-10, Q68), and the Telegram collector
(`homedeck-telegram`, owner decision 2026-12-11, Q69). Adding a network client to any other
crate is a violation.

**Why.** The product handles other people's source code and secrets. Trusting it rests
entirely on the data not going anywhere.

**How it is enforced (since 2026-07-27; rewritten 2026-09-06 and 2026-09-12).** This
stopped being text and became a mechanism: the `network isolation` step of
`cargo xtask gate` reads every crate manifest and fails if an HTTP client is declared. The
reason is the shape of the failure — a crate that gains an HTTP client behaves identically
until the day it makes a request, so "someone will catch it in review" does not work here.
Same approach as the webview's isolation: not a convention, a mechanism
(`crates/xtask/src/network_isolation.rs`).

Between 2026-09-06 and 2026-09-12 the check allowed **no** exception at all, which was a
stronger statement than this invariant makes. That was possible only because S13's API
path was unreachable: it had moved to `homedeck-ai-api`, a crate the workspace excluded,
so the transport was in no binary, no `Cargo.lock` and no `cargo deny` graph (owner
decision 2026-09-06, Q41 — the reason was cross-platform rather than tidiness, since
`keyring` wants Secret Service on Linux and was compiled there for code no user could
reach).

**Owner decision 2026-09-12 finished the stage instead of keeping a dead path alive**, so
the exception named in the first paragraph is real again — and the check now enforces two
things rather than one:

- `homedeck-ai-api` was then the only crate that may declare a network client (Q68 later
  added a second, below). Every other member is refused exactly as before.
- Only `homedeck-cli` and `homedeck-desktop` may depend on it. This is the half that
  matters now that the transport is back in the product: a client reachable from
  `homedeck-engine` or a domain crate would sit *underneath* the pipeline, where every
  export passes through it and no user action gates it. Keeping it above the engine is
  what makes "only on an explicit user action" a property of the dependency graph instead
  of a promise in a doc comment.

Adding a name to that permitted list is an owner decision, not a build fix. Three further
gates sit in front of an actual request, and the first one is why a fresh installation
still reaches no network at all: `Config::ai_api_enabled` is `false` by default, a bundle
must be one the installation itself produced, and a bundle carrying critical findings is
refused unless the user explicitly overrides. All three run in
`homedeck_ai_api::plan::SendPlan::check`, *before* the key is read — so a refused send is
not observed by the credential store, let alone by a provider.

**Owner decision 2026-12-10 (Q68) added the second name** to the permitted list:
`homedeck-transcribe-updates`, under the same two rules — it may declare a client, and only
the two front ends may depend on it. Its requests are narrower than the API path's: they
start only from a button (never at start-up or on opening the module), go over HTTPS to an
allowlist of hosts (GitHub and Hugging Face and the hosts they redirect downloads to) that
is checked again on every redirect, and carry no user data — they ask for release and model
metadata and download files that are verified by SHA-256 before use. The transcription work
itself (`homedeck-transcribe`) stays offline, and the engine it runs is given only explicit
local paths, never an option that would let it download a model by itself; a test pins
that. Nor does the network decide which program runs: the catalog fetched from this
repository may add or change models, but its engine section is passed over, so where the
engine comes from and the arguments it gets (only `--gpu-backend` with a known value) are
set by the built-in catalog or by the person's own local one.

**Owner decision 2026-12-11 (Q69, D2) added the third name:** `homedeck-telegram`, under
the same two rules, plus conditions of its own. Collection is off by default and starts
only from a button, after a sign-in; its state is always visible and one click pauses it; it
speaks MTProto to Telegram's servers only and holds no HTTP client. MTProto goes over raw
TCP, which none of the HTTP names the check knew would have revealed, so `grammers-client`,
`grammers-mtsender`, `grammers-mtproto` and `tokio` are on the list of network crates too:
only a client crate may declare them. The check also refuses a `libsql` in `Cargo.lock`:
`grammers-session`'s default feature brings it, and a binary holding both `libsql` and our
bundled `rusqlite` does not link on Windows, so `grammers-client` is declared with
`default-features = false` and one SQLite remains. What it may do on the network is
invariant I11.

The checker subtracts `workspace.exclude` from the member globs, as cargo does. It did not,
and the first thing the 2026-09-06 exclusion produced was the check reporting the product
in violation because of a crate the product did not build. That code stays, exclusion or
no exclusion: a checker whose idea of membership differs from cargo's is wrong in both
directions.

## I2. The source is immutable

An export never writes, renames or deletes anything inside the source project folder.
All work happens on a copy in the staging directory.

**Why.** People run this against their working project. Corrupting the source is
unacceptable under any circumstances, cancellation and failure included.

**How it is enforced (since 2026-09-06).** In `homedeck_engine::run_export`, before the
pipeline computes a single path — the one layer both front ends go through. An output
directory that resolves inside the source root fails with
`EngineError::OutputInsideSource`.

It used to be checked only in `homedeck-cli`, which left the desktop shell — which calls
the engine directly — free to stage a bundle inside the user's own working tree, pick it
up as a source on the next run, and, with `keep_staging_folder = false`, recursively
delete a directory inside their project.

The comparison runs on a *prospective* path
(`homedeck_core::validate_destination_outside`): the destination is resolved through its
longest existing ancestor rather than created first. A check that runs `create_dir_all`
before refusing leaves a stray directory inside the source tree, which is this invariant
broken by the code meant to hold it — the CLI did exactly that until this date. The same
function now serves all three callers (engine, CLI `--out`, `homedeck-sanitize`), where
the rule was previously written three times and behaved differently in each.

Reading a project's Git state counts too. Since libgit2 2.0 a status or a working-tree diff
writes refreshed stat data into `.git/index` by default, so every such query passes
`update_index(false)`, and a test beside each reader (`homedeck-diff`, `homedeck-engine`,
`homedeck-reports`) compares the index before and after (2026-12-22).

## I3. A secret never leaves the redactor

The value of a detected secret never reaches a log, a report, the history, the database,
an error message or the clipboard in the clear. Redaction is applied before anything is
written.

**Why.** A tool that logs the secrets it finds becomes a source of leaks itself.

**How it is enforced (strengthened 2026-09-07).** Four mechanisms, because this invariant
has the most surfaces of any of them and each was broken at least once:

- `crates/xtask/src/report_redaction.rs`, a gate step: raw project content is reachable
  only through `text::read_text_unredacted`, and every report calling it must be declared
  there with a sentence saying why what it reads is safe. Adding the call without the
  entry fails the build.
- `homedeck_engine::LogLine` is constructible only through `LogLine::of`, which redacts —
  the activity log cannot be written to except through the redactor.
- The progress channel's `log`/`log_info` closures redact before sending. Until
  2026-09-07 they did not, and a secret reached the CLI's stderr and the desktop window
  live, in the clear. Any new consumer of that channel inherits the fix.
- Redacting twice never reveals (since 2026-11-30). Text that already holds the
  redactor's own placeholders is not re-read as keys or secrets, and a candidate that
  runs past a placeholder is trimmed to start after it instead of being dropped, so a
  secret next to a placeholder cannot hide behind it.
  `crates/homedeck-security/tests/redaction_edges.rs` pins it:
  `re_redacting_url_credentials_keeps_the_placeholder_and_reveals_nothing`,
  `a_password_right_after_a_placeholder_is_still_redacted`,
  `a_forged_placeholder_prefix_does_not_shield_a_real_secret`.
- The system inventory writes a secret (a Wi-Fi password, a recovery key, a product key,
  a credential-bearing file) only below its `SECRETS/` folder, and only when the run was
  asked for secrets; without that it does not read one. The engine tests
  `a_secret_stays_in_secrets_and_nowhere_else` and
  `without_the_option_no_secret_is_written_anywhere`
  (`crates/homedeck-inventory/src/engine/tests.rs`) and
  `a_secret_is_dropped_when_secrets_are_not_included` (`ctx/tests.rs`) enforce it, and
  every report text passes through the redactor whatever wrote it.
- `crates/homedeck-security/tests/i3_no_secret_leak.rs` asserts no serialized `Finding`
  contains a substring of the original value, and `tests/utf8_boundaries.rs` proves the
  redactor does not panic — a panic mid-redaction leaves the caller holding the
  unredacted input.

## I4. Byte figures are preserved

Size in bytes is reported everywhere the previous version reported it. Tokens are an
additional metric alongside, never a replacement.

**Why.** A direct owner decision (2026-07-22): bytes are what people read, and what
tells you the real volume of data.

**How it is enforced.** `homedeck-tokens` owns the byte formatting, ported verbatim from
the previous implementation, and `tests/golden/` compares whole generated artifacts
against that implementation's real recorded output. A byte figure that changed shape, or
disappeared in favour of a token count, fails the comparison rather than being noticed by
a reader.

## I5. Artifact formats stay backward compatible

Report file names and the structure of `manifest.json`, `PROJECT_PROFILE.json`,
`06_security_scan.json`, SARIF 2.1.0 and `ARCHIVE_SET_MANIFEST.json` are a contract.
Changing one requires bumping `schema_version` and recording the decision.

**Why.** These artifacts are consumed by other tools and by people; changing a format
quietly breaks someone else's process.

**How it is enforced.** The same golden comparison in `tests/golden/`, plus every
artifact writer carrying its own `schema_version`. The version is the deliberate part: a
format may change, but not silently — the number moves and the decision is recorded in
the project's decision log. Changing a field without moving it is what the golden
test exists to make loud.

## I6. Cancelling never corrupts state

Every long operation can be interrupted at any moment. A cancelled or failed run does
not overwrite the snapshot baseline and leaves behind no partial data presented as
complete.

**Why.** Otherwise the next differential export produces a wrong answer.

**How it is enforced.** Cancellation is checked inside each step's loops rather than only
between steps, and the archive writers build into a staging file that is moved into place
only once complete — a cancelled run leaves last week's archive exactly as it found it.
Proven by `homedeck-engine/tests/cancellation.rs`, and in `homedeck-archive` by
`a_cancelled_run_leaves_no_half_written_archive_behind` and
`a_failed_run_leaves_an_existing_archive_of_the_same_name_untouched`. Cancelling inside a
single very large file interrupts it too: both archive writers read each member through a
cancellable reader, and the export's ZIP and 7z writers and the sterile copy's packer are
covered by `tests/cancellation_mid_file.rs` (an ignored test run by the weekly
performance job).

## I7. Walking, copying and extraction are safe

Symlinks are never dereferenced while walking a tree, and a planned file is opened
without following a link. When extracting an archive, each member's target path is
validated before anything is written (path-traversal safety).

**Why.** Otherwise a specially crafted project or archive escapes the destination
directory.

**How it is enforced.** One primitive, `homedeck_core::safe_join`, used by every path
that resolves an outside-supplied path component — archive extraction and, since
2026-09-07, `homedeck init --hook`'s `core.hooksPath`. Symlinks are refused at the walk
and never packed. The copy step does not leave a window between the walk and the read:
it refuses a link standing where a file was planned, and the open itself does not follow
one (`O_NOFOLLOW` on Unix; on Windows `FILE_FLAG_OPEN_REPARSE_POINT` followed by a check of
the open handle), so a path swapped for a link after the check is refused rather than
read (`crates/homedeck-engine/src/copy.rs`). One gap remains: both flags apply to the last
path component only, so a *parent directory* swapped for a link is still resolved by the
operating system. `homedeck-archive/tests/security.rs` feeds the extractor every
malicious member shape and asserts nothing is written outside the destination; the
symlink half is covered by `#[cfg(unix)]` tests that run on the macOS and Linux gate legs.
The System module's process actions follow the same shape: they are reachable only
through `VerifiedTarget`, which holds a handle (Windows) or pidfd (Linux) opened for the
exact PID and start time, so an action cannot land on a process that merely reuses the
PID, and `homedeck-system` refuses protected processes and every action while homedeck runs
elevated (`an_elevated_homedeck_refuses_every_action_before_touching_anything` in
`crates/homedeck-system/src/action/guard.rs` opens nothing and lists nothing for any
action). Paths are compared with `Path::components`, never by splitting on a separator — a
backslash is a path separator on Windows only, and that difference had already hidden one
traversal defect for months (Q21).
A knowledge pack brought in from elsewhere is the same kind of untrusted archive
(`crates/homedeck-knowledge/src/packs/import.rs`): its ZIP directory is read first and a link
or special member refuses the file before anything is extracted (`homedeck-archive` would
write a link member as a plain file), extraction goes through the same `safe_join` with size,
count and depth limits into a scratch folder, only `pack.toml`, `checksums.sha256`, the parts
and `state.json` of chat folders and Markdown notes may be in it, and every checksum must match
before the folder is moved into place; verification hashes only the files a no-follow walk
found, never a path named inside the checksum file (`import_refuses_links`,
`import_refuses_entries_outside_the_pack`, `import_enforces_size_and_count_limits`).

## I8. The core does not depend on the interface

No `homedeck-*` crate depends on Tauri or on the frontend; the whole core builds and
tests headless. Dependencies point strictly downward, and cycles are forbidden.

**Why.** The CLI, automation and testability all rest on this — and mixing the layers is
what made the previous version Windows-only.

**How it is enforced.** Structurally: `homedeck-desktop` is a workspace member that
depends on the crates, and no crate depends back. `cargo xtask gate` builds and tests the
whole workspace headless on three runners, so a crate that grew a Tauri dependency would
fail to build where no webview exists. The dependency direction itself is read
mechanically by `crates/xtask/src/network_isolation.rs`, which parses every member's
manifest — the same walk that enforces I1.

## I9. Detector quality thresholds are never lowered

The precision/recall thresholds of `homedeck-security`'s corpus test are not lowered to
make a build green. A drop in recall is a defect in the detector, not a reason to edit
the test.

**Why.** Secret detection is the product's central value; degrading it quietly is more
dangerous than a red build.

**How it is enforced.** `crates/homedeck-security/tests/corpus.rs` scores every detector
against a labelled corpus of positives and negatives and asserts the metrics directly, so
a regression fails the gate with the numbers in the message rather than needing someone
to read a log. Its own module doc states the rule in the imperative — lowering a threshold
to make the test pass is forbidden, and a recall drop is a defect to report. The corpus is
append-only in spirit: cases are added, never removed to make a number look better.

## I10. Switching autostart and running the inventory never reach beyond the user

Switching an autostart entry changes only an entry of the current user, never deletes
anything, can be undone by switching it back, and is refused while homedeck runs as
administrator or root. The system inventory never asks for elevated rights: a section
that needs them is skipped with its reason.

**Why.** An application that edits system-wide startup entries, or quietly escalates to
read more of the machine, can break a computer it was only asked to describe. Everything
here must stay inside what the person at the keyboard already owns.

**How it is enforced.** `homedeck_system::verify_autostart` is the one route to a change:
it re-reads the entry, matches its fingerprint and refuses anything it cannot classify.
`crates/homedeck-system/src/autostart/toggle.rs` tests
`only_user_entries_and_xdg_overrides_can_be_switched` (machine-wide and unsupported kinds
are blocked), `elevation_blocks_everything_and_a_preset_block_survives`,
`an_entry_whose_state_is_unknown_is_not_switched` and
`a_change_the_system_did_not_take_is_an_error`. The change is a state flag — a
`StartupApproved` value, a `Hidden=true` override in the user's `autostart` folder, a
`launchctl disable` — so switching back restores it. The inventory has no code path that
requests elevation, and
`a_section_that_needs_admin_is_skipped_with_its_reason_when_not_elevated`
(`crates/homedeck-inventory/src/engine/tests.rs`) pins the skip. The inventory crate
declares no HTTP client, which the network-isolation gate (I1) reads.

## I11. Telegram is read-only

The collector never sends, edits or deletes a message, never joins a chat, never accepts an
invitation and never marks anything as read. It reads the chats of the library and nothing
else, with the account's own session. A message, a name, a telephone number, an invitation
hash and a secret never reach a log or an error text.

**Why.** The account is the person's, and so are the chats. A collector that could write
could be made to speak in their name through a bug or through a message crafted to steer
it; one that cannot, cannot. Reading leaves the unread counters, the "read" marks and the
online status untouched, which is what a person expects of an archive.

**How it is enforced.** An allowlist, not a list of forbidden names: the test
`the_crate_never_calls_a_writing_telegram_method` reads every source file of
`homedeck-telegram` and fails on any raw request (`tl::functions::…`) or client method that
is not on a short list of reads, with the writing method names spelled out as a second net.
`the_scanner_refuses_what_it_is_there_to_refuse` shows that the scanner rejects a
`SendMessage`, a `JoinChannel`, a `client.send_message(…)` and the rest, so a scanner that
stopped matching fails the build instead of passing everything. `grammers_is_used_only_in_the_gateway_files`
keeps the library behind the crate's own `TelegramGateway` trait, and
`only_grammers_client_is_declared_and_without_its_default_features` pins the dependency.
The session file is owner-only, `-wal` and `-shm` included, and a failure to restrict it is
an error (`a_failure_to_restrict_permissions_is_an_error_not_a_warning`). Whether Telegram
shows any trace of a read-only session (an extra entry in *Active sessions* is expected,
unread counters and "read" marks are not) is checked by the owner with a live account.

## I12. A note is written only by the person

The user's notes (`knowledge.sqlite`) are written only by an action the person took: the
note editor's Save, or `homedeck knowledge notes create`. The assistant can propose a note and
nothing more, and an outside agent over MCP cannot even propose one.

**Why.** A note is what the person decided to keep, and the assistant reads the archive,
which is text written by strangers. A message crafted to steer the model must not be able to
plant a "fact" that later answers will quote back as the person's own knowledge.

**How it is enforced.** The tool `save_note_draft` never opens the notes database: it checks
the draft and returns it (`save_note_draft_saves_nothing`,
`save_note_draft_refuses_what_a_note_may_not_be` in `crates/homedeck-knowledge/tests/tools.rs`).
`homedeck mcp` does not offer it (`every_offered_tool_reads_only_and_drafts_are_never_offered`
in `crates/homedeck-cli/src/mcp/telegram.rs`). In the window a draft from an answer opens the
editor, and only its Save calls `knowledge_save_note` (`opens a draft with the answer and its
confirmed sources, saved only on Save` in `apps/desktop/ui/src/modules/assistant/knowledge.test.tsx`).

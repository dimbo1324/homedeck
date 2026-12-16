# homedeck

*Formerly codepack.* The product was renamed on 2026-11-29; the old names it read are
still understood (see [Upgrading from codepack](#upgrading-from-codepack)).

**Turn a source folder into a clean, safe snapshot you can hand to anyone — and look after
the computer it was made on.**

Point it at a project and it produces an archive plus a set of reports fit to give to a
colleague, a new joiner, a non-technical stakeholder, or a language model. The point is
not compression — it is **not leaking your secrets** when a project leaves your machine:
API keys, tokens, passwords, `.env` files.

Everything runs **locally**. Nothing is uploaded, ever.

---

## Contents

- [What you get](#what-you-get)
- [Install](#install) — [download](#download), [verify](#verify-a-download), [unsigned builds](#unsigned-builds), [updating](#updating), [from codepack](#upgrading-from-codepack)
- [Quick start](#quick-start)
- [Commands](#commands)
- [Where output goes](#where-output-goes)
- [What gets excluded](#what-gets-excluded)
- [Archive formats](#archive-formats)
- [The whole project in one file](#the-whole-project-in-one-file)
- [Sterile copy](#sterile-copy)
- [The desktop modules](#the-desktop-modules)
- [The System module and process control](#the-system-module-and-process-control)
- [System inventory](#system-inventory)
- [Transcription](#transcription)
- [Asking a model about your chats](#asking-a-model-about-your-chats)
- [Hand a bundle to a local agent](#hand-a-bundle-to-a-local-agent)
- [Ask a model directly](#ask-a-model-directly)
- [Let an agent ask for itself (MCP)](#let-an-agent-ask-for-itself-mcp)
- [Scanning git history](#scanning-git-history)
- [Labelled redaction](#labelled-redaction)
- [Pre-commit use](#pre-commit-use)
- [In CI](#in-ci)
- [Logs](#logs)
- [Guarantees](#guarantees)
- [Documentation](#documentation)
- [Developing](#developing)
- [Changelog](CHANGELOG.md)

---

## What you get

Two ways to use it, both over the same engine — neither is a wrapper around the other.

**Desktop app.** A set of modules you switch between from the top bar (`Alt` `1`
onward, in the order of the bar), each laid out as a horizontal row of cards. **Pack** is the export product: pick
a project, adjust settings and safety, review a preview tree where you can override what
goes in and what stays out, watch the run, and open the result, history and analytics.
**System** shows the processes running on this computer and the ports they occupy, and can
act on a process. **Disk** and **Environment** look at the machine and change nothing, and **Autostart**
switches your own startup entries off and on, never deleting one. **Inventory** records the
whole computer before a reinstall, and the **Guide** explains every part in plain words — see
[The desktop modules](#the-desktop-modules). A small question-mark icon beside anything that
needs explaining gives a hint on hover and a fuller explanation on click. Dark and light
monochrome themes, each module with its own slight tint, folder watching, and a tray icon:
closing the window keeps homedeck running there, and the tray's Quit exits.

It opens at a size your monitor can actually show, and picks its interface scale to suit
it — on a small or heavily scaled display that means starting zoomed out rather than
cramped. Change it with `Ctrl` `+`, `Ctrl` `-`, `Ctrl` and the mouse wheel, or the readout
in the status bar; `Ctrl` `0` hands it back to the monitor. Whatever you choose is
remembered, and a different monitor is measured afresh rather than inheriting a scale that
suited the old one.

**Command line** — the `homedeck` binary. Twenty-one commands plus the MCP server, a stable
exit-code contract, and `--json` on everything.

**MCP server** — `homedeck mcp`, for a coding agent rather than a person. Same engine,
same answers, spoken over a pipe.

A finished export contains the selected source files, a directory structure report, git
history and optionally a patch, a full text dump, roughly thirty analysis reports, an
`AI_CONTEXT` folder written for a language model, a security scan (including SARIF), and
a manifest describing all of it.

### Screenshots

Taken from the interface running on its built-in sample data, so nothing on them comes
from a real computer.

| System | Inventory |
|---|---|
| ![The System module: processor, memory and what is slowing the computer](docs/images/homedeck-system.png) | ![The Inventory module: where to save and which groups to record](docs/images/homedeck-inventory.png) |
| **Disk** | **Guide** |
| ![The Disk module: volumes and how full they are](docs/images/homedeck-disk.png) | ![The Guide: every feature explained in plain words](docs/images/homedeck-guide.png) |

## Install

**Current release: 2.3.1** (2026-11-30). See [CHANGELOG.md](CHANGELOG.md). Releases up to
2.2.0 were published as codepack.

### Download

Ready-made installers of the latest release — each link always points at the newest
version:

| System | Download | Notes |
|---|---|---|
| Windows 10/11 (x64) | [homedeck-windows-x64-setup.exe](https://github.com/dimbo1324/homedeck/releases/latest/download/homedeck-windows-x64-setup.exe) | per-user install, no administrator rights |
| macOS (Apple silicon) | [homedeck-macos-arm64.dmg](https://github.com/dimbo1324/homedeck/releases/latest/download/homedeck-macos-arm64.dmg) | unsigned: right-click → Open the first time |
| Linux — Debian, Ubuntu | [homedeck-linux-amd64.deb](https://github.com/dimbo1324/homedeck/releases/latest/download/homedeck-linux-amd64.deb) | includes the `homedeck` CLI |
| Linux — Fedora, RHEL | [homedeck-linux-x86_64.rpm](https://github.com/dimbo1324/homedeck/releases/latest/download/homedeck-linux-x86_64.rpm) | includes the `homedeck` CLI |
| Linux — any distribution | [homedeck-linux-x86_64.AppImage](https://github.com/dimbo1324/homedeck/releases/latest/download/homedeck-linux-x86_64.AppImage) | `chmod +x`, then run |

Checksums for these files: [SHA256SUMS-latest.txt](https://github.com/dimbo1324/homedeck/releases/latest/download/SHA256SUMS-latest.txt).
Every release, with the same files under versioned names, is on the
[Releases page](https://github.com/dimbo1324/homedeck/releases).

**Windows.** Use the installer above, or build it yourself
with `cargo xtask package` (below). The repository itself holds no binaries. The installer
sets homedeck up for the current user, with no administrator rights; before anything is
installed it shows a consent page that the computer's owner must accept. Installing a newer
version replaces the older one in place, and an earlier codepack installation is removed
(its program files and shortcuts, never your data).

**macOS.** Use the `.dmg` above, or build one with `cargo xtask package`. CI builds and
inspects the disk image on every release; it has not yet been tried by hand on a real Mac.

**Linux**, and **building from source on any platform**:

```bash
cargo xtask package
```

On Windows this produces the NSIS installer; on Linux, `.deb`, `.rpm` and an
`.AppImage`; on macOS, a `.dmg`. Each lands under its own `target/release/bundle/<format>/`,
with a `SHA256SUMS.txt` beside it.

The `.deb` and `.rpm` also install the CLI at `/usr/bin/homedeck`, its man page
(`man homedeck`), and completions for bash, zsh and fish — everything the Quick start
below runs. The NSIS installer, the `.dmg` and the AppImage do not; on Windows, macOS, or
from the AppImage, build the CLI separately:

```bash
cargo build --release -p homedeck-cli
```

### Verify a download

Compare the file with the checksum file beside it in the Release:

```powershell
Get-FileHash .\homedeck_<version>_x64-setup.exe -Algorithm SHA256
```

```bash
sha256sum -c SHA256SUMS.txt        # macOS: shasum -a 256 -c SHA256SUMS.txt
```

If the release carries `SHA256SUMS.txt.asc`: `gpg --verify SHA256SUMS.txt.asc SHA256SUMS.txt`
(a Release names each pair `SHA256SUMS-<format>.txt` and `SHA256SUMS-<format>.txt.asc`; the
release workflow makes the signature, and only once the owner has put a signing key into
the repository). The public key will be published as `docs/release-signing-key.asc` once
the owner creates it.

A checksum proves the file arrived intact, not who made it. Every file in a Release is
also built by [`release.yml`](.github/workflows/release.yml) rather than on anyone's own
machine and carries a build-provenance attestation, which names the workflow run and the
commit that produced it. With the [GitHub CLI](https://cli.github.com/):

```bash
gh attestation verify <the downloaded file> --repo dimbo1324/homedeck
```

### Unsigned builds

Nothing is code-signed yet, so each system warns once:

- **Windows (SmartScreen):** choose **More info**, then **Run anyway**.
- **macOS (Gatekeeper):** right-click the app and choose **Open**, or remove the
  quarantine flag: `xattr -dr com.apple.quarantine /Applications/homedeck.app`. An
  unsigned disk image may be reported as damaged on Apple Silicon; the same command
  applies.

**If your antivirus flags it.** An unsigned installer from a small publisher sometimes
trips heuristic scanners. homedeck does not use executable packers, its binaries and
installer carry version metadata, and every build publishes its checksums — compare the
hash with the Release's checksum file before trusting a warning either way. Code signing
removes most of these warnings.

### Updating

There is **no auto-update** of homedeck itself, by decision: it never checks the network
for a newer version of itself. To update, download the new release and install it over
the old one; settings and history stay. (The Transcription module can update its own
speech engine and models, but only when you press its button — see
[Transcription](#transcription).)

### Upgrading from codepack

The installer's identifier is now `dev.homedeck.desktop`. On Windows, installing homedeck
removes an earlier per-user codepack installation for you (its program files and
shortcuts, never your data); elsewhere, remove the old package yourself. Your settings and
history migrate automatically on the first start, and the old file names are still read:
`.codepack.toml` and `.codepack-allow` in a project, and the `CODEPACK_RAR` environment
variable. The command is now
`homedeck`, the desktop binary `homedeck-desktop`, and the MCP tools `homedeck_preview`,
`homedeck_scan`, `homedeck_explain` and `homedeck_export` — update your MCP client's
configuration and any scripts that call the old names.

### If the window opens blank on Linux

White or black, with the process otherwise running: this is a known WebKitGTK defect.
The DMABUF renderer it has enabled since 2.42 fails to draw on a noticeable share of
configurations — proprietary NVIDIA drivers and some Wayland sessions and virtual
machines most often — and it is the single most common Linux complaint about Tauri v2
applications in general, not something specific to this one. Work around it by setting
this before launching:

```bash
WEBKIT_DISABLE_DMABUF_RENDERER=1 homedeck-desktop
# or, on older builds:
WEBKIT_DISABLE_COMPOSITING_MODE=1 homedeck-desktop
```

homedeck does not set this for you: on an unaffected system DMABUF draws noticeably
faster, and disabling it for everyone to help a fraction would be a bad trade.

## Quick start

See what an export would include, without writing anything:

```bash
homedeck preview .
```

Then produce the bundle:

```bash
homedeck export . --preset "Claude Code" --out ../out
```

Six presets ship: `Claude Code`, `ChatGPT`, `Code Review`, `Security Audit`, an onboarding
preset (its name is kept verbatim from the previous, Russian-language version — an unknown
`--preset` value prints the exact list), and `PR Review`, which narrows the export to
uncommitted changes for discussing one pull request rather than a whole project.

A token budget can be a number or a **model name**, resolved through a built-in table you
can extend with your own file — no rebuild needed:

```bash
homedeck export . --budget Claude
homedeck export . --budget 200k
```

If a file is missing from the bundle and you cannot see why:

```bash
homedeck explain src/main.rs
```

It answers with one of four verdicts — included, excluded (naming the rule), not in the
diff selection, or not planned at all (naming the skipped directory) — and all four are a
success, because "it was excluded, here is why" is the explanation working.

## Commands

| Command | What it does |
|---|---|
| `export` | The full pipeline: plan → copy → structure → git → text dump → analytics → manifest → archive |
| `preview` | What an export would include. Writes **nothing** |
| `scan` | Find secrets and risky code. `--staged` is the pre-commit mode |
| `verify` | Re-scan a bundle that already exists — the only check its recipient can run |
| `explain <file>` | Why one file did or did not make it into the export |
| `onefile <project>` | The whole project's readable source in one Markdown or text file |
| `sanitize` | Sterile copy: code with comments stripped and reformatted, optionally archived |
| `handoff <bundle>` | Point a coding agent on this machine at a finished bundle |
| `ask <bundle>` | Ask a model about a bundle. Uses the network, and only when you have switched the integration on |
| `key set\|status\|clear` | The API key, in your OS credential store. Read from stdin, never from a flag |
| `init --hook` | Install the pre-commit hook into this project |
| `settings export\|import` | Move one configuration between machines, so a team exports alike |
| `mcp` | Serve the Model Context Protocol on stdin/stdout, for a coding agent |
| `history` | Previous runs. `history --compare BASE TARGET` lists the files added, removed and modified between two successful exports of the same project, by the `#` numbers the list shows |
| `inventory` | A read-only record of this computer before a reinstall: hardware, software, settings and the data that is easy to lose. See [System inventory](#system-inventory) |
| `transcribe run\|status\|updates\|rollback` | Recordings to Markdown, text, PDF and JSON on this machine; `updates` is the one subcommand that uses the network. See [Transcription](#transcription) |
| `knowledge search\|context\|reindex\|notes\|packs` | Search a saved archive of Telegram chats, your notes and knowledge packs; local only. See [Searching an archive of Telegram chats](#searching-an-archive-of-telegram-chats) |
| `telegram status\|login\|logout\|dialogs\|library\|run\|recheck\|trim\|backfill\|check\|export-json\|import-chatimport` | The Telegram collector and the archive's upkeep. See [Collecting Telegram chats](#collecting-telegram-chats) |
| `assistant ask\|profiles` | Ask a model about the archive through local search tools. See [Asking a model about your chats](#asking-a-model-about-your-chats) |
| `doctor` | Environment diagnostics |
| `completions <shell>` | A shell completion script |

**Exit codes are a contract** you can build a pipeline on: `0` success, `1` error,
`2` bad arguments, `3` critical secrets found, `4` the Telegram archive is held by the
homedeck window. A real failure always outranks "secrets
found" — a run that broke never reports `3`, because that would tell your pipeline the
scan result can be trusted when it cannot.

**`--json`** works on every command. It carries a schema version, goes only to stdout, and
leaves progress and errors on stderr, so `homedeck export --json | jq` does not break on
the first log line.

## Where output goes

In the desktop app, and for `homedeck onefile` without `--out`, results are saved to
**your Desktop** unless you choose another folder: the XDG desktop directory on Linux, `~/Desktop`, or the OneDrive
Desktop on Windows when that is where your Desktop lives, falling back to your home
directory. The desktop app asks the operating system for its Desktop folder first.
`homedeck inventory` without `--out` saves there too. After saving a file the desktop app
opens the folder in your file manager with the file selected; that is the **Open the
folder after saving** setting in Pack, on by default, and the command line never does it.
`homedeck export` without `--out` keeps writing beside the project (its parent folder), which
suits scripts and CI where there is no Desktop. Output is never written inside the project
being exported — that is refused.

## What gets excluded

A base list of about 18 directory names — `node_modules`, `dist`, `build`, `.git`,
`venv`, `coverage`, and similarly common build/dependency artifacts — is always ignored,
ported verbatim from the previous version. `explain <path>` names the rule that excluded
any given file, and `preview` lists what an export would include before it writes
anything.

**That list matches case-insensitively on every platform, including Linux.** On Windows
and macOS this is simply correct — their file systems treat
`Build` and `build` as the same name. On Linux, where the file system is case-sensitive,
it means a project with a case-sensitive `Env/`, `Build/`, or `Dist/` directory that holds
real source rather than a dependency or an artifact loses it from every export, reported
as "excluded: build artifact" — a plausible-sounding reason that does not invite a second
look. This is a deliberate trade-off: keeping matching uniform across the three platforms
a team might work from beats an exact-on-Linux rule that would make the same project
behave differently depending on who exported it.

**There is currently no way to override this for a same-named directory.**
`.exportignore`'s `!`-negation and `.homedeck.toml`'s `always_include_dirs` both rescue a
file or a directory only from a *custom* exclusion rule — base-list and detected-stack
pruning happens first, in the directory walk itself, before either mechanism is consulted
at all (matching legacy's own `should_ignore_dir(...) or is_symlink` ordering). If a
project genuinely needs a directory whose name collides with the base list, the only
present workaround is renaming it. Letting `always_include_dirs` reach past base-list
pruning would change a deliberately ordered, tested precedence rule, and is an open
question rather than something changed unasked.

## Archive formats

ZIP by default, everywhere. 7z is available when you want smaller archives. homedeck reads
7z bundles back as it does ZIP ones (`verify`, `handoff`, the MCP server and the desktop
app), through a stricter extractor that refuses links, duplicate names and encrypted
archives. A 7z bundle carries no Unix file permissions on the files inside it, unlike
ZIP.

**RAR** is written by RARLAB's own `rar` (or `Rar.exe`, part of WinRAR), never by homedeck
itself: RAR's encoder is proprietary and the UnRAR licence forbids building one. homedeck
looks for the tool in this order — the `HOMEDECK_RAR` environment variable, your `PATH`,
then the standard install folders (`%ProgramFiles%\WinRAR`, `/usr/local/bin`, `/usr/bin`,
`/opt/homebrew/bin`) — and `homedeck doctor` shows what it found. Without the tool, RAR is
refused before anything is written, with instructions for installing it. Reading a `.rar`
bundle back needs the same kind of tool; encrypted, split and RAR 4 archives are
refused.

```bash
homedeck export . --archive-format 7z
homedeck export . --archive-format rar      # needs RARLAB's rar installed
homedeck sanitize --source . --archive ../clean.zip
```

For `sanitize`, the file extension picks the container; `--archive-format` overrides it.
`sanitize --archive` refuses to replace a file that already exists; add `--force` to allow it.

## The whole project in one file

For pasting a project into a chat, or reading it top to bottom, `onefile` writes every
readable source file into a single document:

```bash
homedeck onefile .                                  # Markdown, on your Desktop
homedeck onefile . --out ../project.txt --format txt
homedeck onefile . --safe-mode balanced --paths absolute
homedeck onefile . --tree --split-tokens 200k --dry-run
homedeck onefile . --changed uncommitted --exclude docs/old.md
```

- **Markdown** (the default) gives each file a `` ## `path` `` heading and a fenced block
  labelled with its language; **TXT** separates files with 80-character `=` rules and a
  `FILE: path` line.
- Paths are **relative** to the project unless you ask for `--paths absolute`.
- Safety modes: `safe` (the default) leaves out every sensitive file and redacts secrets;
  `balanced` leaves out credential files and redacts secrets; `full` includes everything,
  **unredacted** — only for a file that never leaves your machine.
- `--tree` starts the document with a tree of the files it holds. `--dry-run` reports the
  files, the size, a token estimate and the number of parts, and writes nothing.
- `--split-tokens N` (`200000`, `200k` or `1M`) splits the output into
  `<name>.part1.<ext>`, `<name>.part2.<ext>`, … of at most about `N` tokens each. A file is
  never cut in half: one larger than the limit gets a part of its own, with a warning.
- `--changed uncommitted` keeps only the files the repository sees as modified or
  untracked; `--changed last-export` keeps those added or modified since the last
  successful `export` of this project.
- `--include PATH` and `--exclude PATH` (repeatable) override the selection for one file —
  a bare file name matches that name in every folder. `--include` never overrides the
  safety mode: a sensitive file stays out in `safe` mode.
- Binary content is detected and skipped. The file is written to a `.partial` name and
  moved into place only when complete, and it is never written inside the project.

## Sterile copy

A standalone action, not a step of the export: it builds a copy of the project with
comments removed by real parsers (tree-sitter, never regular expressions) and the code
reformatted wherever a suitable formatter is found on your `PATH`.

```bash
homedeck sanitize --source . --archive ../project-sterile.zip
```

`--out` is only needed if you also want the folder. With just `--archive`, the copy is made
in a temporary directory that cleans itself up, and one file is the whole result. You can
ask for both:

```bash
homedeck sanitize --source . --out ../sterile --archive ../project-sterile.zip
```

The archive contains exactly the files this run produced, plus
`STERILE_COPY_REPORT.json`/`.md` — so whoever receives it gets the account of what was
stripped, skipped and redacted alongside the code it describes.

## The desktop modules

Switch between them in the top bar or with `Alt` `1`, `Alt` `2` and so on, in the order of
the bar; the Guide is always last. Paths are shown plainly, without Windows' `\\?\` prefix.

| Module | What it does |
|---|---|
| **Pack** | The export product, and the single-file export with a copy-to-clipboard button. See the sections below. |
| **System** | Processes and ports, with CPU, memory and disk columns, and actions on a process. See [below](#the-system-module-and-process-control). |
| **Disk** | Where space went: folder sizes, the largest files, and folders that are build output you could reclaim (`node_modules`, a Rust or Maven `target`, Python virtual environments and caches, Gradle caches, .NET build output and similar). Read-only: it never deletes. A link chosen as the starting folder is refused. |
| **Environment** | Developer tools found on this machine with their versions (each is run with its version option), environment variables with secret values masked, and the `PATH` entries. Read-only. |
| **Autostart** | The programs that start with the system or at login, by the mechanism each operating system uses. Command lines are redacted. Your own entries can be switched off and on (undoable, nothing is deleted, only for your own user); system-wide entries are listed but left alone, and nothing can be changed while homedeck runs as administrator. |
| **Inventory** | Runs the [system inventory](#system-inventory): the questions wait a minute and default to yes, and the result folder opens when it is done. |
| **Transcription** | Recordings to text: one file, several, or whole folders, one to ten at a time, with a live console of stages, progress and machine load, and the engine and models kept current from the screen. In its own green-and-indigo style. See [Transcription](#transcription). |
| **Telegram** | A saved archive of Telegram chats: search with a demo archive, the collector (sign-in, the library of chats, the tray), the archive's upkeep and knowledge packs, media, and the move from ChatImport. See [Collecting Telegram chats](#collecting-telegram-chats). |
| **Assistant** | Questions about the archive in a conversation, with cited sources (Chat), your notes, saved searches, topics and packs (Knowledge), and the providers (Models). See [Asking a model about your chats](#asking-a-model-about-your-chats). |
| **Guide** | Every part of homedeck explained in plain words, in English and Russian. The help hints link into it. |

**Help hints.** A question-mark icon beside a setting, a column or a result shows a short
hint on hover or focus; clicking it opens a fuller explanation with a link to the matching
part of the Guide.

**The tray.** Closing the window hides it and homedeck keeps running in the tray, so a
watched project or a running export is not interrupted; "Show homedeck" in the tray (or
starting the app again) brings the window back, and "Quit" exits. Where no tray icon can be
created, closing the window exits.

**The clipboard copy is always redacted, whatever the safe mode.** Pack's "copy to
clipboard" puts a file's text on the clipboard with secrets replaced, even when the
safe mode is `full`. Only a file that `onefile` or an export writes to disk in `full` mode
is unredacted.

## The System module and process control

**System** lists the processes running on this computer and the ports in use — TCP and
UDP, IPv4 and IPv6, with each socket's state and the PID and name of the process that owns
it. The lists are read straight from the operating system (`/proc` on Linux, the Win32
process and IP Helper interfaces on Windows, libproc on macOS), and reading them makes no
network connection of any kind. Network traffic per process is not shown, because the
operating systems do not give it without administrator rights; you see connection counts.

It can also act on a process: lower or restore its priority, suspend or resume it, ask it to
close, end it, or end it with its child processes. The rules are strict, because acting on
the wrong process can hurt:

- **Only confirmed actions.** Every action is confirmed in the interface, and acts only
  through a verified target — a handle the application opened for the exact process (its
  PID *and* its start time), so a process that exited and whose PID was reused is never
  hit instead.
- **Protected processes are refused.** The operating system's own and critical processes,
  homedeck's own, other users' processes, and any process whose identity cannot be read.
  A process that is not on that list can still be acted on, for example a desktop shell.
- **Refused when homedeck runs as administrator or root.** An elevated application could
  otherwise act on most of the machine. Run it as a normal user.
- **Suspended processes are written to a journal** in the application's data folder and
  resumed on a normal exit, from the tray Quit, on `SIGTERM`,
  `SIGINT` or `SIGHUP`, and at the next start after a crash or a forced kill. A process
  that is still suspended after all that can be resumed from the interface.
- **A Windows resume removes one suspension from every thread** of the process, including
  a suspension homedeck did not add — a process another tool suspended is resumed too.
- **Restoring a lowered priority may be refused on Linux and macOS**, which do not let an
  unprivileged process raise a priority it lowered. The interface says so instead of
  failing silently; on Windows it works.

## System inventory

`homedeck inventory` records this computer before a reinstall or a move to a new one:
hardware, disks and their health, encryption, network, devices and drivers, accounts,
installed programs and package lists, developer tools, browsers, settings, certificates,
logs, and the data that is easy to lose, with backups of what can be restored.

```bash
homedeck inventory                    # asks two questions, writes to your Desktop
homedeck inventory --out ~/backup --yes
homedeck inventory --no-secrets --json
```

| Option | What it does |
|---|---|
| `--out DIR` | The folder the result folder is created in. Default: the Desktop |
| `--no-secrets` | Do not read or write Wi-Fi passwords, recovery keys or product keys |
| `--yes` | Take the default answer (yes) to every question instead of asking |
| `--sections ID,...` | Run only these sections. Default: all of them |

The result is one folder: `README.txt` (what is where, and how to restore), `Summary.txt`
(one line per section), `Full_Report.txt` and `Combined_Report.txt`, `report.json` for a
program to read, `sections/` (one file per section), `backup/` (what can be restored:
drivers, Wi-Fi profiles, bookmarks, configuration, package lists), `diagnostics/`, and
`SECRETS/` only when you agreed to secrets.

- **Read-only, local, no network.** It runs listing commands and reads files on this
  machine; it never refreshes a package index or checks for updates.
- **It never asks for administrator rights.** A section that needs them is skipped and
  the summary says why; start it from an elevated shell yourself if you want those
  sections.
- **Secrets stay in `SECRETS/`.** Without your consent nothing secret is even read, and
  with it the secrets are written nowhere else. Keep that folder on encrypted storage,
  not on the disk you are about to wipe. On Windows the folder keeps the permissions of
  the place it was written to (inherited access rules); on Linux and macOS it is limited
  to your user.
- **Bookmarks are copied as they are.** A bookmarked address can carry a token in its
  query string, so treat `backup/bookmarks` as private.
- **Two questions** (continue without administrator rights; include secrets) wait 60
  seconds on a terminal and then take yes. `--yes`, or input that is not a terminal, takes
  yes at once.

## Transcription

The Transcription module (and `homedeck transcribe`) turns recordings into text on this
machine: MP3 and MP4, and M4A, WAV and MKV. Speakers are told apart ("Speaker 1",
"Speaker 2"…) across the whole recording, and every phrase keeps its time from the start.
Each recording gets a folder with:

- `name.md` — Markdown, phrases grouped by speaker;
- `name.txt` — one line per phrase, `[00:12:34] Speaker 2: text`;
- `name.pdf` — a printable A4 document with a speaker legend and a colour per speaker;
- `name.json` — the detailed result, with the time of every word;
- `name.transcribe.log` — the engine's log.

**Where results go.** Your Desktop by default, or a folder you choose. One recording gets
`<folder>/<name>/`; several get a common `homedeck-transcripts_<UTC time>/` with a folder
per recording inside. Recordings are only read, never changed.

**Several at once.** Give files, or folders to search (subfolders included unless you turn
that off). One recording runs at a time by default; up to ten can run in parallel. Each
needs memory (about 2.5 GB with GigaAM, about 4 GB with Cohere), and the screen forecasts
the total before you start and warns when it will not fit. Recordings of any file size
work: only the audio track is extracted, the video is not decoded, and nothing is held in
memory whole. A recording longer than about 37 hours is refused, because cutting it would
renumber its speakers.

**The console** shows each recording's stage (extracting the audio, loading the model,
detecting speech, recognising, telling speakers apart, writing the documents, printing the
PDF), the share done and left, the time left, recognised phrases as they come, and the
machine's load: processor, memory, GPU (Windows) and each engine process. While a run
works, the computer is kept from going to sleep (power settings are not changed).

**What it needs.** The [CrispASR](https://github.com/CrispStrobe/CrispASR) engine and its
models in a tools folder (the module's setting, else `HOMEDECK_TRANSCRIBE_TOOLS`, else
`TRANSCRIBE_TOOLS`, else `~/tools/transcribe`), `ffmpeg` and `ffprobe` on `PATH`, and
Microsoft Edge, Google Chrome or Chromium for the PDF. The engine cannot open paths with
non-Latin characters, so the tools folder must not contain any. Which model serves which
language comes from a catalog: GigaAM for Russian, Cohere Transcribe for English, German,
Spanish and Portuguese, Whisper for the rest. **Compare models** runs a fragment of one of
your recordings through each and lets you choose; your choice wins.

**Updates — the module's only network access.** "Check for updates" asks GitHub (the
engine's releases) and Hugging Face (the models) what is published, and only when you press
it. "Update" downloads what you select over HTTPS from those hosts only, verifies every
file by SHA-256 before using it, starts a new engine once to make sure it works before
switching to it, and keeps the previous engine and model for **Roll back**. The model
catalog itself has three layers: the one built into homedeck, a newer one published in
this repository (fetched by the same button), and models you add by hand. The engine is
never allowed to download anything by itself.

```bash
homedeck transcribe status
homedeck transcribe run -l ru "D:/recordings/meeting.mp4"
homedeck transcribe run -l en -j 3 --formats md,txt ~/interviews
homedeck transcribe updates            # what is newer; nothing is installed
homedeck transcribe updates --apply    # download, verify and install it
homedeck transcribe rollback engine-gpu
```

| Option of `run` | What it does |
|---|---|
| `-l CODE` | The language spoken (`ru`, `en`, `de`, `es`, `pt`, …). Required: it is not guessed |
| `--model ID` | A catalog model instead of the one chosen for the language |
| `--speakers N` / `--max-speakers N` / `--no-speakers` | Exactly N people; at most N (default 8); do not tell speakers apart |
| `--track N` | The audio track, from 0 |
| `--hotwords FILE` | Names and terms, one per line, for a model that takes them (Cohere) |
| `--speech LEVEL` | How speech is found before recognition: `sensitive` keeps quiet and short phrases, `standard` (default) is the engine's own setting, `strict` ignores weak sound, `off` reads the whole recording. Try `sensitive` or `off` when phrases drop out |
| `--clean-audio` | Filter the sound for speech first: rumble and hiss cut, steady noise reduced, quiet dialogue raised |
| `--cpu` | Processor only; by default the GPU build runs and a failure is repeated on the processor |
| `--out DIR` | Where results go. Default: the Desktop |
| `-j N` | Recordings at the same time, 1 to 10 |
| `--formats md,txt,pdf,json` | Which documents to write. Default: all four |
| `--no-recursive` | Do not search subfolders |
| `--document-language en\|ru` | The language of the labels inside the documents |
| `--dry-run` | Show what would be transcribed, where, and with which model |

## Searching an archive of Telegram chats

The **Telegram** module opens a saved archive and searches it as you type; **Open the demo**
lets you try it on invented messages, with no account and no key. The same search is on the
command line:

`homedeck knowledge` searches a folder of chats saved by ChatImport. Everything stays on this
machine and the archive is only read; the search index is kept apart from it, in homedeck's
own data folder, and can be deleted at any time.

```bash
homedeck knowledge search 'bank account -wine' --period "last week"
homedeck knowledge search '"residence permit" OR visa chat:@example_group has:link'
homedeck knowledge search bank --archive "D:/archives/ChatImport" --sort oldest --json
homedeck knowledge context @example_group 4821 --before 5 --after 10
homedeck knowledge reindex
```

Without `--archive` the folder `ChatImport` on your Desktop is used. A word matches any part
of a text, in any language, without regard to case, accents or the dots of "ё".

| In a query | What it means |
|---|---|
| `bank account` | Both |
| `"bank account"` | This exact phrase |
| `-wine`, `-"red wine"` | Without it |
| `brou OR santander`, `fee (brou \| santander)` | Either |
| `chat:@name` | One chat, by title, username, link, folder name or id |
| `period:7d`, `period:"last week"`, `on:2026-11-30`, `since:2026-11-01 until:2026-11-15` | Dates, in your time zone (`--zone` for another); `until:` is exclusive |
| `has:link`, `has:media`, `has:photo`, `has:video`, `has:voice`, `has:audio`, `has:document`, `has:sticker` | What it carries |
| `is:reply`, `is:forward`, `is:edited`, `is:thread-start`, `is:deleted`, `is:service` | What it is; deleted and service messages are hidden unless asked for. A thread is a message with its replies, a forum topic, or one sender's run of messages a few minutes apart |
| `topic:banks` | A topic of your own `topics.toml` (below) |
| `from:555000111` | A sender, by numeric id |
| `len:>200` | Longer than 200 characters |

Periods are understood in English, Russian and Spanish. "Last week" is Monday to Monday;
"the past week" and `7d` are the last seven days up to now. The answer names the exact bounds
it used. A text of one or two letters is looked for in the newest 20,000 messages only, and
the answer says so.

### Notes, topics and knowledge packs

What you decide to keep goes into **notes**: a title, a Markdown text, tags, the messages it
rests on and how long it holds. Write one on the Assistant's **Knowledge** slide, or press
**Save to knowledge** under an answer: the assistant only ever drafts a note, and nothing is
saved until you press Save. The assistant searches the notes too and marks one whose time has
passed as outdated. Notes live in `knowledge.sqlite` in homedeck's data folder and are never
deleted on their own.

**Topics** are lists of words, phrases and words to leave out, in `topics.toml` in homedeck's
settings folder (`knowledge/topics.toml`); every message is matched against them, the Knowledge
slide counts them, and `topic:<id>` searches one.

A **knowledge pack** keeps whole months of some chats apart from the live archive, with a
checksum of every file, in the archive's `_packs` folder. Create one as a copy, or **move
months out** of the archive (the collector will not fetch them again), export it to a `.zip`
or `.7z` to carry away, import it on another computer (it is checked as an untrusted file:
no links, no paths outside the pack, size and count limits, every checksum), switch it on so
the search and the assistant see it, or merge it back into the archive. The Data slide of the
Telegram module does all of it.

```bash
homedeck knowledge notes create --title "Bank X" --text "Opens an account without a residence card" --tag banks
homedeck knowledge notes search "account" --current-only
homedeck knowledge packs create --title "Banks 2024" --since 2024-01 --until 2024-12
homedeck knowledge packs move-out --title "Before 2024" --before 2024-01          # a preview
homedeck knowledge packs move-out --title "Before 2024" --before 2024-01 --yes
homedeck knowledge packs export <id> --out D:/packs/banks-2024.zip
homedeck knowledge packs import D:/packs/banks-2024.zip --mount
homedeck knowledge packs verify <id>
```

Every command that deletes shows what it would do until it is given `--yes`.

## Collecting Telegram chats

The same module also collects the groups and channels you choose into that archive. It signs
in with **your own** application keys from [my.telegram.org](https://my.telegram.org):
`api_id` is kept in the settings, `api_hash` in the operating system's credential store
(Windows Credential Manager, macOS Keychain, the Secret Service on Linux) and never shown
again. The code Telegram sends and a two-step password are used once and never stored.

homedeck only **reads** Telegram: it never sends, edits, deletes, joins or marks anything as
read, and it reads only the chats on the **Library** slide. Collection starts with **Start
collection** on the Overview slide, keeps running while the window is hidden in the tray
(where it can be paused), and resumes on the next launch until you stop it. The demo
archive is never collected into: choose a folder on the Settings slide first.

The **Library** slide can also list the account's own groups and channels to add one with a
click, and shows what the last lookup of each entry found. The **Data** slide trims the oldest
history (always shown first), **digs deeper** for older history (a trimmed part included),
starts a recheck against Telegram and repairs the archive's state files. **Media** downloads
are off by default; the Settings slide chooses the kinds and the largest file, and a file is
hidden until it is complete and gets a neutral extension.

```bash
homedeck telegram status                     # keys, session, archive and library; reads only
homedeck telegram login                      # phone, code and password from stdin
homedeck telegram dialogs --json             # the account's groups and channels
homedeck telegram library add @example_group --name "Example"
homedeck telegram library disable @example_group
homedeck telegram run                        # collect in this console until Ctrl-C
homedeck telegram run --once --chat @example_group   # catch one chat up, then stop
homedeck telegram recheck --days 3           # compare the recent days with Telegram
homedeck telegram trim 25                    # a preview; add --yes to delete
homedeck telegram backfill --deeper          # the next run fetches older history again
homedeck telegram check --repair
homedeck telegram export-json --chat @example_group --out chat.json
homedeck telegram logout
```

A command that needs the session refuses with exit code 4 while the homedeck window holds
the archive: two programs must never use one Telegram session at once. `run` stops on Ctrl-C
after writing what it holds; a second Ctrl-C ends it at once.

### Moving from ChatImport

homedeck reads and writes ChatImport's archive format byte for byte, so the archive is used
where it is, and going back to ChatImport stays possible.

1. Note how many records each chat has (`chatimport chats list`) and run `chatimport check`.
2. Quit ChatImport from its tray and switch off its autostart entry (the Autostart module can
   do that).
3. **Telegram → Settings → Move from ChatImport → Show what would be imported**, then
   **Import**; or `homedeck telegram import-chatimport` (a preview) and `--yes`. The settings,
   the library and the archive folder are taken over, `api_hash` goes into the system's
   credential store, and ChatImport's session file is never read.
4. Sign in here, then end ChatImport's session in Telegram (Settings → Devices) and delete its
   session file: it is full access to the account.
5. Start collection and compare: no chat lost records, `homedeck telegram check` is clean,
   new messages arrive.

To go back, stop collection here and start ChatImport again; it continues from the files
homedeck wrote.

## Asking a model about your chats

The **Assistant** module answers questions about the archive in a conversation. The model finds
facts only through search tools that run on this computer, answers, and cites the messages it
used; "How I searched" under an answer lists every step. A cited message is a confirmed source
only if a search of that conversation really returned it, and anything else is shown as
unconfirmed.

- **Try it with no key and no network:** the **Demo** profile answers on this computer. Open the
  demo archive in the Telegram module (or from the Assistant's own prompt) and ask about "the last
  30 days".
- **A real model:** in **Models**, pick a profile (Ollama or LM Studio on this computer, or NVIDIA,
  OpenRouter, OpenCode Zen, Groq, OpenAI or Anthropic), paste the key (it goes straight into the
  system's credential store and is never shown again), load the provider's list of models, and
  switch on **Allow sending to a model**. A subscription to a chat service is not an API key: the
  API is paid separately.
- **What leaves this computer:** the question, the conversation and the fragments the searches
  found. Names of senders never do (they are `u1`, `u2`…), secrets, phone numbers and e-mail
  addresses are masked, and every request is kept where you can read it under **What was sent**.
  Nothing is sent while the switch is off, and the Demo profile and a model on this computer send
  nothing anywhere.
- An answer is plain text with a little formatting; an address in it is never a link.

The same from a terminal:

```bash
homedeck assistant profiles
homedeck assistant ask "What was said about rent?" --period "last month"   # the active profile
homedeck assistant ask "Anything about visas?" --profile demo --archive ./ChatImport --json
homedeck key --profile groq set          # the key of one profile, from stdin
```

## Hand a bundle to a local agent

Claude Code and Codex run on your machine and read your filesystem, so there is nothing to
upload:

```bash
homedeck handoff ../out/myproject.zip --agent claude-code --question "Find the auth bugs"
```

It writes `AI_HANDOFF.md` into the bundle — a briefing that says where to start and warns
that the snapshot is partial by design — and prints the command to run there. A `.zip` is
unpacked beside itself first, because an agent cannot read a project inside an archive.
The desktop app offers the same thing on the Result page.

Nothing is sent anywhere and nothing is launched. This command cannot reach the network at
all — that is `ask`, below, and it is a separate, deliberate act.

## Ask a model directly

The other half of the same idea, for when the model is not on your machine. Off by
default: until you switch it on, nothing in homedeck can open a connection.

```bash
homedeck key set                 # reads the key from stdin, never from a flag
homedeck ask ../out/myproject.zip --dry-run
homedeck ask ../out/myproject.zip -q "What are the biggest risks here?"
```

`--dry-run` prints exactly what a send would include — how many context files, how large,
roughly how many tokens, and what the security scan found — and sends nothing. Run it
first. The answer from a real send is appended to `AI_ANSWER.md` inside the bundle, so it
outlives the terminal.

Three things have to be true before anything leaves:

- The integration is switched on (`ai_api_enabled`, off in a fresh installation).
- A key is in your OS credential store — Credential Manager, Keychain or Secret Service.
  Never in the settings file, which is a file you can export and share with your team.
- The bundle carries no critical security findings. If it does, the send is **refused**,
  and `--override-critical` is a separate flag you type out rather than a prompt you click
  through. The exit code for that refusal is `3`: the command worked, and what it found is
  why nothing was sent.

The key is read from stdin because an argument is visible to every other process on your
machine and lands in your shell history, and neither is something homedeck can clean up
afterwards. Piping from a password manager is the intended shape:

```bash
pass show anthropic | homedeck key set
```

In a terminal it will prompt instead — and tell you plainly that it cannot hide what you
type. The desktop app's settings screen has a masked field for that.

The desktop app offers the same flow on the Result page, with the send plan shown before
the button does anything.

## Let an agent ask for itself (MCP)

Handing a bundle over is a one-way gesture: the assistant reads what it was given, and
when a file is missing it can only guess why. `homedeck mcp` closes that loop — it speaks
the Model Context Protocol over stdin/stdout, so an agent already running on your machine
can ask the same questions you ask at the terminal.

Point Claude Code at it:

```bash
claude mcp add homedeck -- homedeck mcp
```

or, for any client that reads a JSON config:

```json
{
  "mcpServers": {
    "homedeck": { "command": "homedeck", "args": ["mcp"] }
  }
}
```

The project tools:

| Tool | What the agent gets |
|---|---|
| `homedeck_preview` | What an export would include and what it would drop, and why. Writes nothing |
| `homedeck_scan` | Secrets in the working tree, in the staged changes, or anywhere in the git history |
| `homedeck_explain` | Why one specific file is in or out — the question a bundle alone cannot answer |
| `homedeck_export` | The full pipeline. The only tool that writes anything, and it says so |

And the Telegram archive's, read only, over the archive the application is set to and the
packs switched on, with the assistant's own privacy (senders as `u1`, `u2`…, secrets, phone
numbers and e-mail addresses masked, a citation marker on every message):

| Tool | What the agent gets |
|---|---|
| `telegram_list_sources` | The chats and topics that can be searched |
| `telegram_resolve_period` | A period in words turned into exact dates |
| `telegram_search` | A search with the query language above |
| `telegram_context` | A message with its neighbours |
| `telegram_thread` | A whole discussion, in order |
| `telegram_stats` | Counts by day, week, chat, topic or discussion |
| `knowledge_search_notes` | Your notes, an outdated one marked as such |

An outside agent cannot propose a note: it has no screen on which you would confirm it.

It is **stdio, not HTTP**: no port, no network client in the binary, nothing to expose.
The tools call the same code the commands call, so an agent and a person cannot get
different answers about the same project. A tool that fails answers with the reason
rather than an error the model never sees.

## Scanning git history

Deleting a credential from a file does not remove it from the commits that carried it,
and those travel with every clone. This is the check that answers "was a secret ever
committed", which is the question rotation depends on:

```bash
homedeck scan --history
homedeck scan --history --since origin/main
```

Each distinct version of each file is scanned once and every finding names the commit that
introduced it, with the full timestamp. Two limits keep the walk bounded — 500 commits by
default (`--max-commits 0` for all of them) and 8 MB per file version — and **both are
reported**, because a clean result over part of a history is not a clean history.

## Labelled redaction

By default every secret is replaced with the same `<REDACTED>`, so a reader cannot tell
whether two redacted values are one credential or two. Turn labels on and each distinct
secret gets a stable name instead. Labels apply to the text dump and the git reports; the
security scan's JSON and SARIF keep the plain marker, since their format is a contract:

```toml
# .homedeck.toml
redaction_labels = true
```

```text
api.py:    api_key = <REDACTED:s1>
worker.py: token: <REDACTED:s1>      ← the same credential
worker.py: password = <REDACTED:s2>  ← a different one
```

The label is a position in a list, never derived from the value: a hash would let anyone
holding the bundle confirm a guessed password, and the value never leaves the redactor.
Labels are per-bundle, and off by default, so an existing configuration produces exactly
what it always did.

## Pre-commit use

```bash
homedeck init --hook
```

That installs a hook running `homedeck scan --staged` on every commit. It honours
`core.hooksPath`, refuses to overwrite a hook it did not write (`--force` overrides), and
— if `homedeck` is not installed on the machine running it — says so loudly on stderr and
lets the commit through rather than blocking a colleague over a tool they never chose.

```bash
homedeck scan --staged
```

This reads content **from the git index**, not from your working tree — a commit is built
from the index, and the two diverge the moment a staged file is edited again.

Findings you have reviewed and accepted go in a `.homedeck-allow` file beside the project.
The fingerprint is computed from the rule, the file, and the **already-redacted** message —
the secret itself is never an input. Suppressed findings are still counted and printed, so
they never disappear silently.

By default a commit is blocked only by a `critical` finding, which is the published
contract. Raise it when you want to:

```bash
homedeck scan --staged --fail-on high
```

## In CI

`scan` writes SARIF 2.1.0, so findings can become code-scanning alerts:

```bash
homedeck scan --sarif homedeck.sarif
```

There is a ready-made GitHub Action in this repository:

```yaml
permissions:
  contents: read # this job only reads the checkout; it does not need more

jobs:
  scan:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@fbc6f3992d24b796d5a048ff273f7fcc4a7b6c09 # v5.1.0
        with:
          fetch-depth: 0 # only needed for history scanning
          persist-credentials: false
      - uses: dimbo1324/homedeck@e782e85 # pin to a commit, not a moving branch
        with:
          history: "true"
          since: ${{ github.event.pull_request.base.ref }}
          fail-on: critical
      - uses: github/codeql-action/upload-sarif@v3
        if: always()
        with:
          sarif_file: homedeck.sarif
```

The action builds homedeck from source on the runner: there are no signed release
binaries yet, and downloading an unsigned one would be the very thing this tool argues
against. Pin every third-party action by commit SHA, not a moving tag (`@main`, `@v4`) —
whoever owns that action's repository can repoint a tag at any time, and the next run
would execute different code with access to the checkout and the job's token.
`permissions: contents: read` keeps that token from carrying
more access than a read-only scan ever needs, in case one of those actions is ever
compromised.

## Logs

Every run — from either the CLI or the desktop app — writes to a daily log file, kept
alongside a separate `homedeck-panics.log` that a crash writes to directly:

| Platform | Directory |
|---|---|
| Windows | `%LOCALAPPDATA%\homedeck\logs\` |
| macOS | `~/Library/Logs/homedeck/` |
| Linux | `$XDG_STATE_HOME/homedeck/` (usually `~/.local/state/homedeck/`) |

Lines are `INFO`/`WARN`/`ERROR` by default. Set `HOMEDECK_LOG=debug` to also capture
`DEBUG` lines (per-file copy decisions, mainly) for one invocation, or turn on "Verbose
activity log" in the desktop app's settings to keep it on. Files rotate past 50 MB, and
old ones are deleted after 14 days or once the directory passes 200 MB — whichever
comes first. Every line is redacted the same way a report is: a secret that would not
survive into `03_text_dump.txt` will not survive into a log line either.

To attach the log to a bug report without also handing over your username or folder
layout:

```bash
homedeck doctor --collect-logs ./homedeck-logs
```

This copies every file in the log directory into `./homedeck-logs`, with your home
directory replaced by `<home>` in every line first.

## Guarantees

These are held by tests, not by promises in this file:

- **Privacy is absolute, with two doors you open yourself.** Exactly two crates may reach
  the network — the `ask` command's, and the Transcription module's updater — and only the
  two front ends may even depend on them, so no export can carry a request underneath
  itself. A quality-gate step reads every manifest and fails the build if either rule is
  broken. On a fresh installation both doors are shut: `ask` refuses before it reads your
  bundle or touches your key, and the updater sends nothing until you press its button —
  and then only asks GitHub and Hugging Face for published versions and files.
- **The source is immutable.** An export never writes inside the folder it reads — refused
  by the engine both front ends go through, before anything is created on disk.
- **Secrets never reach what homedeck writes.** Not a report, a log, the history, the
  database, an error message, or the text dump — never in the clear.
- **Bundles do not name your machine.** `source_root` and the paths beside it carry the
  project's name, not `C:\Users\<you>\...`, so a bundle handed to somebody else discloses
  neither your account name nor the shape of your working directories. Turn
  `disclose_absolute_paths` on if you would rather have the real paths in your own
  bundles.
- **Copied source files are included unchanged.** An export copies the files it selects
  byte for byte rather than rewriting them, so what keeps a credential out of the archive
  is the *selection*: safe mode excludes `.env` files, key material and similarly named
  files. A live key inside an ordinary source file travels with that file — read the
  security report and the preview before handing a bundle to someone.
- **Byte figures are preserved.** Token counts were added alongside, not instead.
- **Symlinks are never followed** — while walking, while opening a file to copy it (the
  open itself refuses a link, so a file swapped for one after the check is still not
  read), and while reading a bundle back — and extraction is path-traversal safe and
  bounded in size, depth and member count.
- **Process control is gated.** The System module acts only on a process it has verified
  by identity, never on a protected one, and not at all when homedeck runs elevated.
- **Autostart changes stay yours and undoable.** Only your own user's entries can be
  switched, nothing is deleted, and nothing can be switched while homedeck runs elevated.
- **The inventory never elevates, never uses the network, and keeps secrets apart.**
  Anything secret goes only into `SECRETS/`, and only when you agreed.
- **Redacting twice never reveals.** Text that already holds homedeck's own placeholders
  is redacted again without turning a placeholder into a key, and without shielding a real
  secret next to one.

The full registry, with the reasoning behind each one, is in
[docs/architecture/invariants.md](docs/architecture/invariants.md).

## Documentation

| Document | What it answers |
|---|---|
| [docs/architecture/overview.md](docs/architecture/overview.md) | What is actually built, and how the pieces fit |
| [docs/architecture/invariants.md](docs/architecture/invariants.md) | What must never break, and why |
| [docs/architecture/telegram-archive-format.md](docs/architecture/telegram-archive-format.md) | The chat archive on disk, byte for byte |
| [CHANGELOG.md](CHANGELOG.md) | What changed in each release |

## Developing

```bash
python dev_tools_scripts_runner.py list   # the catalogue of routine jobs
cargo xtask gate                          # the full quality gate
cargo xtask fmt                           # format Rust and the frontend
pnpm desktop:dev                          # run the app with hot reload
```

`cargo xtask gate` is the check that must pass: formatting, clippy with warnings denied,
tests, dependency audit, frontend format/typecheck/lint and its vitest suite, the
dev-script suite, agent-rule sync, report redaction, network isolation, and the installer
artifact check. A separate workflow, `e2e-linux.yml`, drives the real desktop window
through `tauri-driver` (locally on Windows: the `e2e-real-window` dev script; the suite is
in `apps/desktop/e2e`). The desktop frontend is React 19 + TypeScript + Vite + Tailwind CSS v4.

Targets **Windows 10/11, macOS and Linux** — the gate runs on all three. `cargo xtask
package` produces an NSIS `.exe` on Windows, `.deb`/`.rpm`/`.AppImage` on Linux and a
`.dmg` on macOS. The Linux packages are built on Ubuntu 22.04, and the build checks that
the desktop binary starts on Debian 12; a separate workflow builds and inspects an unsigned
`.dmg` on macOS.

## License

Licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE))
- MIT license ([LICENSE-MIT](LICENSE-MIT))

at your option.

Unless you explicitly state otherwise, any contribution intentionally submitted for
inclusion in this project, as defined in the Apache-2.0 license, shall be dual licensed as
above, without any additional terms or conditions.

# Changelog

Releases of homedeck, which was called codepack until after 2.2.0. Newest first. Dates are
the day the version was tagged; entries of past releases keep the name they were written
under.

This file is for people who use homedeck. The rule-system changelog for the AI assistants
that build it is a separate file, `.ai/CHANGELOG.md`.

## Unreleased

### Knowledge: notes, topics and knowledge packs

- **Notes**: a title, a Markdown text, tags, the messages it cites and how long it holds, on the
  Assistant's new **Knowledge** slide. **Save to knowledge** under an answer drafts one; nothing
  is saved until you press Save. The assistant searches notes too and marks an outdated one.
- **Topics** from your own `topics.toml`: counted on the Knowledge slide, searched with
  `topic:<id>`.
- **Knowledge packs**: whole months of some chats kept apart from the live archive, created as a
  copy or moved out of it, exported to `.zip` or `.7z`, imported as an untrusted file (links,
  paths outside the pack, sizes and every checksum are checked first), verified, switched on for
  the search and the assistant, or merged back. On the Telegram module's Data slide and with
  `homedeck knowledge packs …`.
- The search groups replies, forum topics and a sender's quick run of messages into
  discussions (`is:thread-start`), recognises the same advertisement posted in several chats,
  and counts messages by day, week, chat, topic or discussion for the assistant.
- `homedeck knowledge notes …` and `homedeck knowledge packs …`.

### Telegram: the collector from the command line, upkeep, media, and the move from ChatImport

- `homedeck telegram run` collects in a console (Ctrl-C stops it after writing what it holds;
  `--once` catches up and stops; `--chat` collects one chat), and `recheck`, `trim` (a preview
  until `--yes`), `backfill --deeper`, `check --repair` and `export-json` do the archive's
  upkeep.
- The Data slide trims the oldest history (always shown first), digs deeper, starts a recheck
  and repairs; the Library slide adds a chat from the account's own list and shows what the
  last lookup of each entry found.
- Media downloads, off by default, with the kinds and the largest file on the Settings slide.
- **Move from ChatImport** (Settings, or `homedeck telegram import-chatimport`): its settings,
  library and archive folder, shown first and taken over on confirmation; its session is never
  read.
- Digging deeper after a trim now fetches the trimmed history again, as ChatImport did.
- The Assistant shows the name behind a pseudonym as `u3 (Ana)` on your screen only; the
  provider never received it.
- `homedeck mcp` gains read-only tools over the archive: `telegram_list_sources`,
  `telegram_resolve_period`, `telegram_search`, `telegram_context`, `telegram_thread`,
  `telegram_stats` and `knowledge_search_notes`.
- Fixed: `homedeck telegram dialogs --json` and `library --json` failed to print; `logout
  --json` reported a signed-in account that never was.

### The Assistant: ask a model about your chats

- A new module, **Assistant**, answers questions about the Telegram archive in a conversation.
  It searches with tools that run on this computer, cites the messages it used, shows how it
  searched, and marks a source it cannot confirm. The **Demo** profile needs no key and no
  network.
- Profiles for Ollama and LM Studio (on this computer), NVIDIA, OpenRouter, OpenCode Zen, Groq,
  OpenAI and Anthropic; the key goes into the system's credential store and is never shown.
- Names of senders are never sent, secrets, phone numbers and e-mail addresses are masked, and
  every request is kept under **What was sent**. Nothing leaves until **Allow sending to a model**
  is on.
- The consent screen has a new paragraph and asks again (version 5).
- `homedeck assistant ask|profiles` and `homedeck key --profile <id>`.

### Telegram: a new module for a saved archive of chats

- Opens a folder of chats saved by ChatImport and searches it as you type, with filters for
  the chat, the period, links, media, replies and deleted messages, the matches highlighted,
  and the messages around any result. **Open in Telegram** goes to the original.
- **Open the demo** writes three chats of invented messages, so that everything can be tried
  without an archive, an account or a key.
- Shows what each chat holds, checks the files without changing them, and exports a chat to
  JSON, without sender names unless you ask for them.
- The Guide opens with `F1`; `Alt+1` to `Alt+8` open the other modules.

### Telegram: collecting chats into the archive

- Sign in with your own `api_id` and `api_hash` from my.telegram.org; the hash is kept in the
  operating system's credential store, the code and a two-step password are never stored.
- The **Library** slide chooses the groups and channels to collect; the Overview starts,
  stops and pauses collection, per chat or all, and shows free disk space and flood waits.
- Collection keeps running in the tray, which can pause and resume it, and resumes at the
  next launch until it is stopped. Telegram is only read.
- `homedeck telegram status|login|logout|dialogs|library`; exit code **4** when the window
  holds the archive.

### Search in an archive of Telegram chats: `homedeck knowledge`

- `homedeck knowledge search` finds messages in a folder written by ChatImport, on this
  machine only: any part of a word in any language, without regard to case, accents or "е"
  and "ё". Phrases in quotes, `-word`, `OR`, brackets, and filters such as `chat:`,
  `period:"last week"`, `has:photo` or `is:reply`.
- Periods are understood in English, Russian and Spanish, and the answer shows the exact
  bounds that were used.
- `homedeck knowledge context` shows a message with its neighbours, and `reindex` builds the
  index again. The archive itself is never changed.

### Transcription: a new module and `homedeck transcribe`

- Recordings to text on this machine through the CrispASR speech engine: MP3 and MP4, and
  M4A, WAV and MKV, of any file size. Speakers are told apart across the whole recording;
  each recording gets Markdown, text, a printable PDF with a speaker legend, a detailed JSON
  with word times, and the engine's log.
- One file, several, or whole folders (subfolders included unless turned off); one to ten
  recordings at a time, with a memory forecast before the start. Results go to the Desktop
  or a chosen folder: one recording gets its own folder, several get a common
  `homedeck-transcripts_<UTC time>` folder with a folder per recording.
- A console with each recording's stage and progress, the run's share done and time left,
  recognised phrases as they come, and the machine's load (processor, memory, GPU on
  Windows, each engine process). The computer is kept awake while a run works.
- The engine and its models stay current from the Components screen or
  `homedeck transcribe updates --apply`: GitHub and Hugging Face are asked only when you
  press the button, every download is verified by SHA-256, a new engine is tried before it
  is used, and the previous engine and model can be rolled back. A three-layer model catalog
  (built in, published in this repository, added by hand) and **Compare models** decide
  which model serves which language.
- Quitting homedeck, or pressing Ctrl-C in `homedeck transcribe` on Linux or macOS, stops
  the engine with the run instead of leaving it working; a run folder left by a crash is
  removed by a later run.
- The module has its own green-and-indigo look with a grain texture, dark in the dark
  theme and light in the light theme.
- Quality controls against dropped phrases and quiet dialogue: **Speech detection**
  (Sensitive, Standard, Strict, Off; `--speech` in the CLI) decides what the engine treats
  as speech, and **Clean up the audio** (`--clean-audio`) filters the sound for speech
  before recognition. Both are remembered, and model comparisons use them too. Hints
  explain film audio tracks and how to compare models on a film.

### Changed

- A second crate may reach the network: the Transcription module's updater, only on its
  button. The installer's consent text and the in-app consent say so, in both languages;
  the in-app consent is version 4, so everyone is asked again.

### Fixed

- `serde_json` 1.0.157 (RUSTSEC-2026-0649, -0650, -0659), and the yanked `serde` and
  `pin-project-lite` versions replaced.
- `git2` 0.22 with libgit2 2.0 (RUSTSEC-2026-0706). homedeck never called the affected
  function, so earlier versions were not exposed.

## 2.3.1 — 2026-11-30

### Download links that always work

- Every release also publishes each installer under a fixed, version-free name —
  `homedeck-windows-x64-setup.exe`, `homedeck-macos-arm64.dmg`,
  `homedeck-linux-amd64.deb`, `homedeck-linux-x86_64.rpm`,
  `homedeck-linux-x86_64.AppImage` — with their own `SHA256SUMS-latest.txt`. The README's
  new download table links them through `releases/latest/download/…`, so the links always
  give the newest version. A release that lacks any of them fails instead of publishing.

### Fixed

- The release workflow's GPG step had lost its line continuations; the commands are back
  on properly continued lines.
- Every `apt-get` call in CI and packaging retries a failed download five times; a
  temporary outage of the Ubuntu mirrors had failed a Linux install check.

## 2.3.0 — 2026-11-30

The first release under the name homedeck.

### Renamed: codepack is now homedeck

The product grew from an exporter into a set of tools for everyday work on a PC, and the
name no longer described it: **homedeck** — *home* because everything stays on your
machine, *deck* because the interface is a deck of modules of cards. Earlier entries in
this file keep the name they were written under.

- The command is `homedeck`, the desktop binary `homedeck-desktop`, the crates
  `homedeck-*`, the MCP tools `homedeck_preview`, `homedeck_scan`, `homedeck_explain` and
  `homedeck_export`. **Update your MCP client's configuration and any script that calls
  the old names.**
- Project files are `.homedeck.toml` and `.homedeck-allow`, and the RAR tool is found
  through `HOMEDECK_RAR`. The old `.codepack.toml`, `.codepack-allow` and `CODEPACK_RAR`
  are still read.
- The installer's identifier is `dev.homedeck.desktop`. Settings and history migrate
  automatically. There is still no network auto-update.
- The repository moves to `github.com/dimbo1324/homedeck`.
- Every surface — the window, the tray, the installer, the documents — uses one logo, the
  dark variant.

### Installing replaces the old version, and the old codepack

Installing a newer homedeck on Windows replaces the older one in place. It also removes
an earlier per-user codepack installation — its program files and shortcuts, never your
data, which homedeck migrates itself on the first start. A missing or broken codepack
uninstaller is skipped quietly and never stops the install. The consent page mentions it.

### The desktop app explains itself

- A small question-mark icon sits beside anything that needs an explanation: hover or
  focus it for a short hint, click it for a fuller explanation in a dialog with a link
  into the matching part of the Guide. The hints cover Pack, System, Disk, Environment,
  Autostart and the settings.
- A new **Guide** module, last in the top bar, describes every part of homedeck in plain
  words, in English and Russian.
- The Pack module is decluttered: explanations moved behind the hints, key badges left the
  bars, and the file reasons, verdicts, export profiles and presets are shown in the
  interface language.
- "Open the folder after saving" (a setting in Pack's settings, on by default and for the
  desktop app only): after a bundle, a single file, a sterile copy or exported settings is
  written, the folder opens in your file manager with the file selected. The command line
  never opens one.
- No English is left in the Russian interface: error messages from the backend, the
  failures reported when an export, scan, sterile copy, single-file export, AI request or
  inventory ends, and size units (Б, КБ, МБ…) all follow the interface language. Numbers
  are unchanged, and reports keep their units.
- The AI panel keeps one visible line saying that sending a bundle leaves this computer.
- README screenshots, taken from the interface on its built-in sample data.

### Stays in the tray, and plain paths

- Closing the window hides it while the tray icon exists; the process keeps running, and
  "Show homedeck" in the tray (or launching the app again) brings the window back. "Quit"
  in the tray really exits. Where no tray icon could be created, closing still exits. The
  tray menu follows the interface language chosen at startup.
- Paths no longer show Windows' verbatim `\\?\` prefix in the project header, history,
  results or messages.

### Process control in the System module

System was a read-only list; it can now act on a process: lower or restore its priority,
suspend or resume it, ask it to close, end it, or end it with its children. Every action
is confirmed, and priority changes and suspensions can be undone from a strip in the
window.

- Actions go only through a verified target — the exact process, identified by PID and
  start time — so a reused PID is never hit by mistake.
- System and critical processes, homedeck's own, other users' processes and processes
  whose identity cannot be read are refused, as are all actions when homedeck itself runs
  as administrator or root.
- Processes homedeck suspended are recorded in a journal and resumed on exit, on window
  close (when there is no tray), on tray Quit, on `SIGTERM`/`SIGINT`/`SIGHUP`, and at the
  next start after a crash or a forced kill.
- Lowering a priority reports the priority it replaced and restores exactly that one; a
  rollback that fails is named. Restoring a priority may be refused on Linux and macOS.
- On Windows a resume removes one suspension from every thread, including a suspension
  homedeck did not add.
- Also new: CPU, memory and disk columns with sparklines, "What is slowing my PC?", and a
  developer-port filter.

### New modules: Disk, Environment, Autostart

Three modules beside Pack and System, reached from the top bar or `Alt` `3` to `Alt` `5`.
**Disk** shows folder sizes, the largest files and reclaimable build output (including a
Maven `target` beside a `pom.xml`). **Environment** lists developer tools with their
versions, environment variables with secrets masked, and `PATH` entries. **Autostart**
lists the programs that start with the system, with command lines redacted. The interface
loads these modules on first use. Disk and Environment never delete or change anything.

Autostart can also switch your own startup entries off and on: turning one off asks first,
and an undo button follows each change. Nothing is deleted. On Windows the entry's
`StartupApproved` record is changed, as Task Manager does; on Linux a `Hidden=true` copy
goes into your own `autostart` folder; on macOS `launchctl disable` or `enable` is used.
Entries that belong to every user, and everything while homedeck runs as administrator,
are listed but not changeable.

### System inventory

`homedeck inventory [--out DIR] [--no-secrets] [--yes] [--sections ID,...]` (with the
global `--json`) records this computer before a reinstall or a move to a new one:
hardware, disks and their health, encryption, network, devices and drivers, accounts,
installed programs and package lists, developer tools, browsers, settings, certificates,
logs and the data that is easy to lose, with backups of what can be restored, in one
folder. It holds a `README.txt` and `Summary.txt`, the full listings, a `report.json`,
and the `backup/` and `diagnostics/` folders. Without `--out` the folder goes to your
Desktop.

- It is read-only and local: it uses no network, never asks for administrator rights, and
  skips, with the reason recorded, the sections that need them.
- Wi-Fi passwords, recovery keys and product keys go only into a separate `SECRETS`
  folder, and only when you agree; `--no-secrets` never even reads them.
- The two questions (continue without administrator rights, include secrets) wait a
  minute and then take yes; `--yes`, or input that is not a terminal, takes yes at once.
- The desktop app's Inventory module runs the same inventory, asks the same questions
  with the same minute-long wait and default of yes, and opens the result folder when it
  is done.
- Configuration files that hold credentials in JSON, XML, plist or INI form go to
  `SECRETS`, not to the readable backup; URL credentials are masked in package lists;
  Wi-Fi exports without secrets carry no key material; a file that cannot be withheld
  is reported, never left readable.
- Windows console tools run with UTF-8 output, so Cyrillic in network, registry, power
  and account sections reads correctly on a Russian Windows; UTF-16 output (`wsl`) is
  decoded.
- Commands run in the result folder, docker talks only to the local engine, git never
  trusts foreign repositories, and steps that might contact the network are not run.
- The search for easy-to-lose data covers local fixed drives only.

### The single-file export grows

`homedeck onefile` gains `--tree`, `--split-tokens N`, `--changed uncommitted|last-export`,
`--include`, `--exclude` and `--dry-run`, and the desktop Pack module gains the same
controls plus a copy-to-clipboard button. The clipboard copy is always redacted, whatever
the safe mode, and the interface now says so.

### Comparing two exports

`homedeck history --compare BASE TARGET` lists the files added, removed and modified
between two successful exports of the same project; the desktop shows the same
comparison. The desktop and the CLI now record a project under one history key, so
"since the last export" sees the other front end's runs.

### Bundles in 7z and RAR can be reopened

`verify`, `handoff`, the MCP server and the desktop app now read `.7z` and `.rar` bundles
as they read `.zip`, through one extractor that refuses links, duplicate names and
encrypted archives. RAR needs RARLAB's tool, as for writing.

### Review checklist

`REVIEW_CHECKLIST.md` names each changed file as `path:line`, the first changed line, when
the diff supplies one.

### Delivery

- A macOS `.dmg` is built by the release workflow, and a separate workflow builds and
  inspects an unsigned `.dmg` whenever something packaging depends on changes. Windows and
  macOS files are signed only when the signing secrets exist; builds are still unsigned
  today.
- Each checksum file in a release gets a detached GPG signature (`.asc`) when the
  repository holds a signing key; the README says how to verify it.
- The Linux packages are built on Ubuntu 22.04, and the build checks that the desktop
  binary needs no newer glibc than Debian 12 provides, so the packages start on Debian 12.
- `setup.exe` and `SETUP.txt` are no longer kept in the repository.
- The installer's consent text covers process
  control, the new modules, switching autostart entries, the inventory, staying in the
  tray and the removal of an old codepack installation.
- A real-window smoke suite (`apps/desktop/e2e`, over `tauri-driver`) runs on Windows
  locally and in a Linux workflow.
- The project is licensed `MIT OR Apache-2.0`.
- The built-in model list is refreshed to the Claude 5.5 generation; Haiku 5.5 has a
  1M-token context window, not Haiku 4.5's 200K.

### Fixed

- Redacting text that already holds homedeck's own placeholders (`<REDACTED>` and its
  labelled forms) no longer reads them as keys or secrets, and a secret written right
  after or running past a placeholder is still redacted. Redacting twice may mask more
  than once; it never reveals.
- A copied source file is opened without following a link, closing the window between the
  walk and the copy in which a swapped-in link could be read. A swapped parent directory
  is still not covered.
- Cancelling inside one large file now interrupts the export's copy step and packing —
  the sterile copy's packer and the export's ZIP and 7z writers — instead of waiting for
  the file to finish.
- When the old data directory is migrated, a directory copy that would drop a link now
  fails and the old data is kept.
- `sanitize --archive` refuses to overwrite an existing file unless `--force` is given.
- The single-file export ignored the diff selection; it no longer does.
- Several refusals in the copy step read as one sentence again.
- Cancelling inside a large file no longer counts the file as a copy error.

### Not done / not verified

- An earlier Windows build was tried by hand and the defects found then are fixed here;
  the Linux packages and the macOS disk image are covered by CI only.
- The macOS System and Autostart modules have not been inspected by a person on a real Mac.
- Known issue on macOS: the licence prompt of the disk image shows the Russian half of the
  consent text garbled (seen in the output of the packaging check); the English half reads
  correctly.
- Nothing is code-signed, so SmartScreen, Gatekeeper and some antivirus products may warn.

## 2.2.0 — 2026-11-29

### The whole project in one file

`codepack onefile <project>` writes every readable source file of a project into a single
document — Markdown by default (a `` ## `path` `` heading and a language-labelled code
block per file) or plain text (`--format txt`: 80-character `=` rules and a `FILE: path`
line). Paths are relative unless you pass `--paths absolute`. The same three safety modes
as an export apply: `safe` (the default) leaves out every sensitive file and redacts
secrets, `balanced` leaves out credential files and redacts, `full` includes everything
unredacted. Binary files are detected and skipped, the file appears only once it is
complete, and it is never written inside the project.

### Results land on your Desktop

In the desktop app and for `codepack onefile`, unless you pick another folder, output now
goes to your Desktop — the XDG desktop
directory on Linux, the OneDrive Desktop on Windows when that is where yours lives —
falling back to your home directory. The desktop app asks the operating system for the
Desktop folder first. `codepack export` keeps its default of the project's parent folder.

### RAR archives, through WinRAR

RAR output now works when RARLAB's own `rar` (or WinRAR's `Rar.exe`) is installed: RAR's
encoder is proprietary, so codepack drives the official tool rather than imitating it. Set
`CODEPACK_RAR` to point at it, or install it on your `PATH` or in its standard folder;
`codepack doctor` shows what was found. Without it, RAR is refused before anything is
written, with installation instructions. Like 7z, a RAR bundle cannot be reopened by
`verify`, `handoff`, the MCP server or the desktop app.

### A new desktop app: modules, and a System view

The interface is rebuilt (React, TypeScript, Tailwind CSS) around **modules** you switch
between from the top bar, each laid out as a horizontal row of cards. **Pack** is the
export product you know. **System** is new: read-only lists of the processes running on
the computer and the ports they occupy — TCP and UDP, IPv4 and IPv6, state, and the owning
process — read directly from the operating system, with no network connection involved.
Dark and light monochrome themes, each module slightly tinted. New light and dark icons.

### Installer

The Windows installer now shows a consent page the computer's owner must accept before
anything is installed. It still installs for the current user without administrator
rights. It uses no executable packer, carries version metadata, and its checksum is
published, which helps antivirus products and you tell it apart from a tampered copy;
code signing is still to come.

### Fixed

- The weekly performance check deleted its own output folder before inspecting it, so it
  could not pass. It now keeps the folder alive until the checks are done.

### Not done / not verified

- Built and tested on Windows 11 only. Linux and macOS are covered by the CI legs; the
  System module's macOS socket code is checked at compile time (struct sizes) but its
  output has not been inspected on a real Mac.
- The installer is unsigned, so SmartScreen and some antivirus products may still warn
  about an unknown publisher. A code-signing certificate is the remedy.
- Reading a `.rar` bundle back (verify, handoff, MCP, the desktop app) is not supported,
  the same as `.7z`.
- The weekly `perf_smoke` scaling check now runs to its assertion for the first time:
  5,000 → 50,000 files cost 10.1x on the CI runner, within the 20x limit.

## 2.1.0 — 2026-09-13

### Ask a model about a bundle

codepack can now send a finished bundle's AI context to a provider and bring the answer
back, from the command line (`codepack ask`) or from the desktop app's Result page. This
completes the half of the AI integration that has existed in the code, untouchable, since
July.

**It is off until you switch it on.** On a fresh installation nothing here can open a
connection: the refusal happens before your bundle is read and before your key is touched.

Your API key goes in your operating system's credential store — Credential Manager,
Keychain or Secret Service — and never in the settings file, which is a file you can
export and hand to a colleague. `codepack key set` reads the key from stdin rather than
from a flag, because an argument is visible to every other process on the machine and
lands in your shell history; piping from a password manager (`pass show anthropic |
codepack key set`) is the shape it is built for. The desktop app has a masked field for
typing one instead. There is no command that prints a stored key.

**A bundle with critical security findings is refused.** Sending one would make the
scanner decorative. Overriding that is a flag you type (`--override-critical`) or a
checkbox you tick, never a consequence of pressing send. `codepack ask --dry-run` shows
exactly what would be sent — how many files, how large, roughly how many tokens, and what
the scan found — and sends nothing; a bundle nothing has scanned is reported as **not
verified**, which is not the same as clean.

Answers are appended to `AI_ANSWER.md` inside the bundle, so a second question does not
destroy the first answer.

### The window fits your screen, and you can zoom it

The app used to open at a fixed 1100×760 regardless of the display it opened on. On a
1920×1200 panel at 150% scaling — a 1280×752 work area — that window was **taller than
the space available**, and the layout was squeezed from the first pixel. It now measures
the monitor and treats the configured size as a ceiling, centred inside the usable area
rather than under your taskbar.

The interface scale adapts too. On a small or heavily scaled display it starts zoomed out
instead of cramped, recalculated each launch, so plugging in a bigger monitor adapts
rather than keeping a scale that suited the laptop. It only ever scales *down* on its own:
enlarging would override the display scaling you chose in your operating system.

And zoom is finally reachable — `Ctrl` `+`, `Ctrl` `-`, `Ctrl` with the mouse wheel, and a
readout with two buttons in the status bar. `Ctrl` `0` hands the scale back to the monitor.
Anything you set is remembered. The slider in Settings also works properly now: its range
was 75–200% while the application only accepts 70–150%, so the most useful setting on a
small screen could not be reached at all, and 200% displayed a window that was at 150%.

### Still true, and still worth saying

Everything else in codepack remains local. Exactly one crate in the whole project is
allowed to reach the network, only the two front ends may even reach that crate, and the
quality gate fails the build if either rule is broken — so no export can carry a request
underneath itself.

### The thing that would not have worked at all

While preparing this release, the first real connection anyone had ever attempted found
that **asking a model could never have worked**. The HTTP client selects its TLS backend
from a build-time feature, and the feature this project had chosen — picked to keep a
restrictively-licensed certificate list out of the build — enabled the transport without
selecting it. Every HTTPS request would have crashed, on every platform, from the day the
code was written in July.

It is fixed: TLS now uses your operating system's own certificate store, which is what was
wanted all along and is what works behind a corporate proxy. Nothing needs OpenSSL any
more, so the Linux packages carry one fewer system dependency. There is now a test that
opens a real connection to the provider and fails loudly if this ever breaks again — it
runs weekly rather than on every build, because a build must not need a network.

### Not done, and worth knowing before you turn the integration on

**No complete exchange with a provider has been made by anyone building this.** The
connection itself is now proven — a real handshake with the real endpoint, checked on
Windows and inside a clean Debian container — but sending a question and reading an answer
needs a real API key, and none was used. Expect the first real ask to be the first real
ask.

A send in progress cannot be cancelled: the HTTP client offers no handle to interrupt a
request that is already in flight, so neither the command line nor the window offers a
cancel button rather than offering one that does nothing.

On the desktop side, `Ctrl 0`, `Ctrl` with the wheel and the status-bar buttons were
verified by reading the code and by the window's own behaviour, but not by driving them
with synthetic input — those reached the webview only intermittently. The window fit and
the `Ctrl +` / `Ctrl -` shortcuts were measured directly against the running window.

## 2.0.1 — 2026-09-08

A correctness and durability release. Nothing you do with codepack changes; what changes
is that Linux packaging now genuinely works, secrets no longer reach places they were
never meant to, and the project has the logs, the release channel and the checks it needs
to sit unattended without quietly rotting.

### Linux is real now

The `.deb` and `.rpm` carry the CLI as well as the desktop app: `/usr/bin/codepack`, its
man page, and completions for bash, zsh and fish. Every released package is installed and
run in a clean `ubuntu:24.04`, `debian:12` and `fedora:41` container before it ships —
which is how the next item was found.

**The CLI would not start on Debian 12 at all.** Built on the CI runner's own Ubuntu
24.04, it required `GLIBC_2.39`; Debian 12 has 2.36, and glibc only ever promises forward
compatibility. It is now cross-built inside a `debian:12` container — the oldest
distribution supported — so one binary runs on all three.

The database and the extracted-bundle cache moved to `$XDG_DATA_HOME` on Linux, out of the
config directory people sync between machines. Existing installations migrate; nothing is
lost. The log directory honours `$XDG_STATE_HOME`. The window no longer opens blank on
common NVIDIA and Wayland setups — the workaround is documented in the README, and a
failed system tray no longer aborts startup.

### Secrets

A secret in the live progress narration was **not** redacted before reaching the CLI's
stderr and the desktop's own window. It is now, through the same function every other
surface already used. `codepack init --hook` no longer follows a `core.hooksPath` that
points outside the repository. The secret scanner reads a very large file up to its
ceiling instead of pulling the whole thing into memory, and an external formatter that
hangs can no longer hang the run with it.

### An activity log

`codepack` now keeps its own log: what an export did, what it skipped and why, rotated
daily and swept by age and total size, with every line redacted on the way in. A release
build that panics writes a separate `codepack-panics.log` — before this, a crash was
completely silent. `codepack doctor --collect-logs DIR` gathers it for a bug report with
your home directory replaced by `<home>`.

### Getting it

Every tagged version is now published as a [GitHub
Release](https://github.com/dimbo1324/codepack/releases), built by CI rather than on
someone's machine, with a build-provenance attestation on each file — verifiable proof of
which workflow run and which commit produced it, which a checksum alone cannot give.
`setup.exe` at the repository root tracks the latest Windows installer, and `SETUP.txt`
beside it records the version, build time, commit and checksum.

### Still not in this release

Unchanged from 2.0.0: no code signing or notarisation, no macOS bundle, no auto-update,
and no interface to the hosted-model API path. The desktop binary in the Linux packages
still carries the newer glibc requirement the CLI no longer does.

## 2.0.0 — 2026-09-06

The first release of the Rust rewrite. The previous product was Project Exporter Desktop
1.0.1 (Python/PySide6, Windows only); this shares its behaviour and none of its code.

### What it does

- **Export.** A source folder becomes an archive plus about thirty reports — structure,
  stack, dependencies, git, security, tokens, an AI context pack and an HTML dashboard.
- **Safety modes.** `safe` (the default), `balanced` and `full` decide what is copied at
  all. Safe mode excludes `.env` files, key material and similarly named files.
- **Secret scanning.** Provider signatures, entropy and structural parsing, with a
  precision/recall corpus test that the build refuses to fall below.
- **Two front ends over one engine.** A desktop app (Tauri + Svelte) and a headless CLI
  with `--json` on every command. Neither shells out to the other.
- **Differential export**, snapshots and history in SQLite.
- **Sterile copy** — strip comments with tree-sitter and reformat with a `PATH` tool into
  a separate destination.
- **Handoff to a local agent**, and an MCP server so an agent can ask for itself.
- **Pre-commit hook** and a GitHub Action.

### Guarantees held by tests

Analysis is entirely local — no crate in the workspace can reach the network. The source
folder is never written to. Secrets never reach a report, a log, the history, the
database or an error message. Symlinks are never followed; extraction is path-traversal
safe and bounded.

### Platforms

Windows 10 and 11, macOS, and Linux: the quality gate runs on all three. **Only Windows
has an installer** — an NSIS `.exe` with a `SHA256SUMS.txt` beside it.

### Not in this release

- Code signing and notarisation. SmartScreen warns about an unknown publisher.
- macOS and Linux installers.
- Auto-update.
- The API path to a hosted model. The offline handoff works; the HTTP client is preserved
  in a package excluded from the build and has no interface yet.
- Mermaid diagram rendering, and `file:line` links in the review checklist.

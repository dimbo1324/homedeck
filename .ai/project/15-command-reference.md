# Command Reference: Per-Layer Commands and Platform Notes

<!-- tier: extended -->

> **Essence.** Lookup material — per-layer commands, the Tauri working-directory trap, the platform notes, and reading a red CI run. Look here for a specific command; the gate, the orchestrator and the always-apply policies live in `11-commands.md`.

Split out of `11-commands.md` on 2026-07-26 so the compiled `AGENTS.md` stays under the
32 KiB of project instructions Codex reads. Nothing was dropped: this is reference you
look up when you need it, while `11-commands.md` keeps everything that applies to every
task. `CLAUDE.md` imports both natively, so Claude sees this in full.

## Direct commands when targeting one layer

```powershell
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo build --workspace
pnpm install --frozen-lockfile
pnpm format                        # Prettier, check only
pnpm format:write                  # Prettier, rewrite in place
pnpm --filter @homedeck/ui typecheck
pnpm --filter @homedeck/ui lint
pnpm --filter @homedeck/ui test     # vitest
pnpm --filter @homedeck/ui build
```

Frontend commands need `pnpm install` once. The frontend is React 19 + TypeScript + Vite +
Tailwind CSS v4 + zustand; `cargo xtask gate` runs its format, typecheck, lint and vitest
suite. `apps/desktop/src-tauri` (crate
`homedeck-desktop`) is a normal workspace member, so `cargo xtask gate` builds and tests
it like any other crate.

## Running the app, and the working-directory trap

`pnpm desktop:dev` runs the app with hot reload; `pnpm desktop:build` bundles it.

**The working directory matters.** The Tauri CLI locates a project by finding
`tauri.conf.json` in a *subfolder* of the current directory. Here the shell
(`apps/desktop/src-tauri`) sits **beside** the frontend (`apps/desktop/ui`) rather than
under it, so from `ui` the config is a sibling and the CLI aborts with "couldn't
recognize the current folder as a Tauri project" — which is why the once-documented
`pnpm --filter @homedeck/ui exec tauri dev` never worked at all.

**Both `desktop:*` scripts were still broken after that fix, and for a second reason
(found 2026-09-12, the first time this session tried to run the app).** They were
`pnpm --dir apps/desktop exec tauri dev`, and `apps/desktop` has no `package.json` —
`pnpm-workspace.yaml` lists only `apps/desktop/ui` — so pnpm cannot treat it as a project
and fails before the CLI is reached at all: `Cannot read properties of undefined (reading
'…/apps/desktop')`. They are now `cd apps/desktop && tauri dev`, which works because a
pnpm script already has the workspace root's `node_modules/.bin` on its PATH, and `cd`
means the same thing in cmd.exe and in sh.

The lesson worth keeping: this command had been documented, corrected once, and still did
not run. A command nobody executes is a command nobody knows is broken — which is the same
shape as the `LIMIT 0` bug in audit S-2 and the vacuous `every_listed_client_is_detected`
test, and it is why `cargo xtask doctor` reporting a tool as present is not the same as
the tool having been used.

`cargo xtask package` (or the `build-installer` script) runs `tauri build` for the host
platform and writes each bundle format into its own directory under
`target/release/bundle/`, each with a `SHA256SUMS.txt` beside it (owner decisions
2026-07-26 and 2026-09-06): an NSIS installer on Windows (`nsis/`), `.deb`/`.rpm`/
`.AppImage` on Linux, and a `.dmg` for the machine's own architecture on macOS (`dmg/`;
the `.app` in `macos/` is the bundler's intermediate, and the checksum file lists only the
`.dmg`). There is no auto-update, by owner decision (Q1).

**`HOMEDECK_TAURI_CONFIG`** names the absolute path of an existing Tauri config file that
`xtask` merges over `tauri.conf.json` with `--config` for that one build. It is how
Windows signing settings (a certificate thumbprint, which exists on one machine) stay
outside the repository; set but not an absolute existing file, `package` fails rather than
quietly building an unsigned installer. `release.yml` writes the file itself.

**Signing** is off until the repository holds the secrets, per platform; a platform with
only some of its secrets fails, with none it builds unsigned. `release.yml` reads, on
Windows, `WINDOWS_CERTIFICATE` (base64 `.pfx`) and `WINDOWS_CERTIFICATE_PASSWORD` (variable
`WINDOWS_TIMESTAMP_URL` optional); on macOS `APPLE_CERTIFICATE` (base64 `.p12`),
`APPLE_CERTIFICATE_PASSWORD`, `APPLE_SIGNING_IDENTITY`, `APPLE_ID`, `APPLE_PASSWORD`
(app-specific) and `APPLE_TEAM_ID`, which also notarises. Linux packages carry no GPG
signature of their own; instead, with both `GPG_PRIVATE_KEY` (armoured secret key) and
`GPG_PASSPHRASE` present, `release.yml` signs every published checksum file and attaches a
detached `SHA256SUMS-<format>.txt.asc` (one without the other fails, neither skips). The
workflow runs on `v*` tag pushes only.

**`setup.exe` and `SETUP.txt` are not in the repository.** A Windows `package` run still
copies the installer to `setup.exe` with a `SETUP.txt` at the root as a local convenience,
but both are untracked and git-ignored (owner instruction 2026-11-29, reversing Q44). The
`installer artifact` gate section passes a checkout with neither; a stale pair that exists
fails it, and the message says to rebuild or delete both.

## Real-window E2E tests

`python dev_tools_scripts_runner.py e2e-real-window` (`--skip-build` reuses the binary)
drives the real release window through `tauri-driver`, with the WebdriverIO suite in
`apps/desktop/e2e` (its own pnpm package; no Rust crate gains an HTTP client). It is not
part of `cargo xtask gate`. Needs `cargo install tauri-driver --locked` plus the platform
driver: `msedgedriver` matching the installed WebView2 runtime on Windows (on `PATH` or in
`MSEDGEDRIVER`), `WebKitWebDriver` (`webkit2gtk-driver`) under `xvfb-run` on Linux, CI in
`e2e-linux.yml`. macOS has no WebDriver for its web view, so it is not covered there.

A plain `cargo build --release` loads the dev-server URL, not the embedded frontend: the
binary must be built with `--features tauri/custom-protocol` after `pnpm --filter
@homedeck/ui build` (the script does both). The app is single-instance, so the run
refuses to start while homedeck is open. It runs on a throwaway profile (`APPDATA` and
`LOCALAPPDATA` on Windows, `HOME`/`XDG_*` elsewhere; never `USERPROFILE`, which stops
WebView2 from starting). No project is opened: the folder picker is a native dialog and a
drop is an OS event, neither reachable by WebDriver, and the product has no other way in.

## Formatting, and the pre-commit hook

`rustfmt` owns `.rs` (`rustfmt.toml`); Prettier owns the frontend and config files
(`prettier.config.mjs`; `.prettierignore` protects `tests/golden/`, test fixtures, and
the generated `AGENTS.md`). `cargo xtask fmt` runs both.

`install-hooks` once per clone points `core.hooksPath` at the tracked `.githooks/`, so
the hook is versioned instead of living in an untracked `.git/hooks`. The `pre-commit`
hook formats **only staged files** and re-stages them; it skips a partially staged file
rather than sweeping its unstaged half into the commit, and skips Prettier with a notice
when `node_modules` is absent. `git commit --no-verify` bypasses it once — the gate still
checks formatting later.

## Adding or changing a dev script

New routine work gets a new script: `scripts/<name>/__main__.py` plus one entry in
`scripts/runner/config/scripts.json` — adding a script changes no Python in
`scripts/runner/`. Settings live in each script's own `config/*.json`; scripts never
import each other, only `scripts/_toolkit`. Resolve tools through
`_toolkit/processes.py` (a bare `"pnpm"` does not resolve on Windows), and let genuinely
Windows-only work refuse with a reason instead of failing part-way.

## `clean-project`, and per-clone git settings

`clean-project` is a dry run by default; it never touches `.env`, signing material,
local databases, or a nested git repository — judging a directory by its contents, since
git reports a wholly untracked one as a single entry. Read its `config/clean.json`
first. It refuses to plan when `git status` cannot see the whole tree, and names the fix.

**Per-clone git settings**, checked by `doctor` as warnings: `core.hooksPath` at
`.githooks` (run `install-hooks`), and on Windows `core.longpaths true`, without which
`clean-project` cannot plan.

## Other tools

RAR output is written by RARLAB's own `rar` / `Rar.exe` (WinRAR), never by homedeck: the
encoder is proprietary. Lookup order: the `HOMEDECK_RAR` environment variable (the old `CODEPACK_RAR` is still honoured as a
fallback), then `PATH`, then the standard install folders (`%ProgramFiles%\WinRAR`, `/usr/local/bin`,
`/usr/bin`, `/opt/homebrew/bin`). `homedeck doctor` prints what it found. The same
rename rule holds for every setting: the `CODEPACK_*` variables and the `.codepack.toml` /
`.codepack-allow` project files are still read when the `HOMEDECK_*` / `.homedeck.*` ones
are absent.

`cargo deny check` needs the `cargo-deny` binary installed separately (`cargo install
cargo-deny`, not a toolchain component; CI uses `taiki-e/install-action`).

`cargo xtask golden` re-runs the archived legacy implementation to rewrite
`tests/golden/reference/`. Developer-machine only: it needs Python 3, and CI never runs
it because the references are committed. Run it when legacy's own output *should* change
— never to make a failing comparison pass.

`cargo xtask ai-api` and `.github/workflows/ai-api-weekly.yml` are **gone** (2026-09-12).
Both existed only because `workspace.exclude` kept `homedeck-ai-api` out of the product
build (Q41), so the gate could not see it and it was preserved rather than maintained.
Owner decision 2026-09-12 finished stage S13 instead: the API path has a command
(`homedeck ask`, `homedeck key`) and a screen, the crate is an ordinary workspace member,
and `cargo xtask gate` formats, lints and tests it on every push like any other. The
version-drift test that compared its hand-written version against the workspace's went
with them — it inherits `version.workspace = true` now, so drift is not expressible.

## Reading a red CI run

A step's log needs admin rights on the repository; a workflow annotation is public. That
gap is why Q21 — the Unix gate failure — sat undiagnosed from July to 2026-09-06. So a
failing gate annotates the section that failed, and the `tests` section annotates every
failing test by name (`--no-fail-fast`, so one round names them all). Read them from the
run's check-runs, and do not remove them to tidy the output.

## The gate's own report (`target/gate-logs/`)

`cargo xtask gate` (audit 2026-09-07, G-2) runs every section and reports all of them
together rather than stopping at the first failure — a version bump the installer-artifact
check would have caught two sections earlier no longer hides behind whichever check
happened to run first. `xtask::gate_report` writes one timestamped directory per run:

```text
target/gate-logs/<YYYY-MM-DDTHH-MM-SSZ>/
    00-summary.txt          every section, its status, and its own timing
    01-format.log           combined stdout/stderr, one file per command-backed section
    02-format-ai-api.log
    03-clippy.log
    04-tests.log
    04-tests.junit.xml      machine-readable, for a CI interface that reads JUnit
    05-deny.log
target/gate-logs/latest/    a plain copy of the run above (not a symlink — creating one
                            needs a Windows privilege most accounts do not hold)
```

Only the sections that are a single external command get a `.log` file; a section built
from several pnpm calls or an in-process check (`frontend`, `dev scripts`, `agents sync`,
`report redaction`, `network isolation`, `installer artifact`) is timed and recorded
pass/fail in the summary, with its own console output unchanged from before this existed
— see `xtask::gate_report`'s own module doc for why. The last 20 runs are kept, oldest
deleted first. Under CI, the same summary is appended to `$GITHUB_STEP_SUMMARY`
automatically, and `target/gate-logs/latest/` uploads as a build artifact when the gate
step fails (`.github/workflows/ci.yml`).

## HomeDeck Server's sections

`server/` is its own Cargo workspace and uv workspace (Q70), so the root sections never reach
it. The gate has two sections for it: `server rust` (fmt, clippy with warnings denied, tests,
`cargo deny` against the root `deny.toml`) and `server python` (ruff, ruff format, pyright,
pytest). `cargo xtask server` runs only those; with `--docker` it adds the tests that need
Docker (`#[ignore]` in Rust, `HOMEDECK_INTEGRATION=1` in Python), which the gate leaves out so
that it runs on a machine without Docker. A missing `uv` skips the Python section with a
notice, and fails it under `CI`.

## Platform notes

Target: **Windows 10/11, macOS and Linux**, as of the owner decision 2026-09-06, which
reversed the 2026-07-26 narrowing to Windows alone. The switched-off code came back with
it; `docs/__arch__/open-questions.md` holds both decisions and the Q21 history.

- Windows: long paths and antivirus interfere with temporary directories; prefer a
  repository-local temp directory in tests.
- No `TODO(cross-platform)` marker survives in source; the 2026-07-26 narrowing left
  only documented history behind it. If a platform ever has to be switched off again,
  comment the code with that marker rather than deleting it — that is what made the
  return a day's work instead of a rewrite.
- Write the platform-independent check, not the one your machine agrees with. A path from
  an archive or someone else's git tree is read with `Path::components`, which splits on a
  backslash only on Windows — Q21 was one traversal test that had been passing on Windows
  and failing on both Unix runners since July for exactly that reason.
- Test helpers under `#[cfg(unix)]` stay: they do not compile on Windows, so they cost
  nothing there, and they carry the invariant I7 symlink coverage.
- `#[cfg(unix)]` is not one filesystem. A test that writes a genuinely non-UTF-8-named
  file to disk needs `#[cfg(target_os = "linux")]`, not `#[cfg(unix)]`: Linux (ext4 and
  friends) stores a filename as an opaque byte string, but macOS's APFS validates it as
  UTF-8 and refuses to create the file at all (`EILSEQ`) — found when the macOS gate
  leg failed on the fixture setup itself, not the code under test (audit 2026-09-07
  remediation, 2026-09-08). The classification logic this exercises has its own
  synthetic-path test beside it that never touches a filesystem, so it stays proven on
  every platform regardless.
- The Rust toolchain is pinned in `rust-toolchain.toml`; do not bypass it. Node and pnpm
  versions are declared in `package.json`.

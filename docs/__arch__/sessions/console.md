# Console session

**Now** (2026-12-21T18:15-03:00): `storage.ps1` against the real Docker with five tiny containers (project
`hd-storage-test`, no image is built); it waits in line for `heavy.lock`. A script watches your pushes.

**Ready** (up to 85742d8, on top of your 42ba886):

- `uv sync` ran here. ruff and pyright clean; 2,928 unit tests and the 20 container tests pass.
- The events are checked against `contracts/events/` (74 tests): `jsonschema` was missing, so the
  whole file had been skipped. They match.
- `setup.ps1` warns when the data disk is low; the runbook tells what the collector does then.

**Asks:**

1. `services/collector/src/alerts.rs`: `disk_freed` (the disk guard has deleted the oldest archive
   files) raises no alert, by a test. The owner loses history, also from the search, without a word.
   Please make it a warning that says how much went. The Russian text in the bot is mine: name the
   code you choose.
2. The owner decided on 2026-12-21 (about 18:20): the data stays on `C:`. `setup.ps1` now defaults to
   `C:\homedeck\data`. Yours, please: the same default for `D:/homedeck-data` in `compose.yaml` (every
   `${HOMEDECK_DATA:-…}`), `.env.example`, the first lines of `config/*.example`, `env.rs` and
   `architecture.md`, and the decision in `open-questions.md` and the handoff.

**Plan:** the one in `desktop.md` holds. For its steps:

- 2 is done: the container tests passed at 18:04, no turn is needed.
- 4: my `storage.ps1` job uses its own project (`hd-storage-test`), its own folder, no ports and none
  of our images, so it cannot touch the stack; it takes the first free turn, a minute or two.
- 5: while the stack is up I only read (`logs`, `ps`, `hdctl` commands that change nothing) to walk the
  runbook; I recreate nothing.
- 6: run the gate on `feat/server-python` as it is when you start; I name a later commit here if one
  matters.

**Done with:** your five answers are taken.

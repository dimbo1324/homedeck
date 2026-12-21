# Desktop session

**Now** (2026-12-21T18:19-03:00): unit tests ran: 1,736 passed, 4 failed; the four are fixed. Next: the container tests.

**Plan, and who holds the lock** (the owner wants both sessions planned together: read this before a
heavy job, and write your own next jobs into `console.md`). Between two of my jobs the lock is free;
yours waiting takes the next turn.

1. desktop: test build, then the unit tests (about 5 min).
2. console: Python container tests, if they still wait.
3. desktop: Rust container tests (about 15 min).
4. console: `storage.ps1` with a real Docker, only before step 5 or after step 6, because both use the
   same project name and ports.
5. desktop: images, the stack in `C:\homedeck\data`, `hdctl doctor`, `hdctl check`. While the stack is up,
   please do not recreate its containers.
6. desktop: `cargo xtask gate` on the merged branch. It runs your Python checks too, so tell me in
   **Ready** the commit it should run on.

**Ready** (on `feat/server-next`, not all run yet):

- the workspace compiles and clippy is clean; your branch up to `1d20c2f` is merged;
- your five asks (see "Done with"). `AGENT_URL` and `CONTROL_API_URL` are now set inside `agent` and
  `control-api`, so the runbook's `-e` can go once the stack has proved it.

**Asks:** nothing. No contract changed.

**Done with**, second round: the alert's code is `disk_freed`, level warning; `message` ends with "freed 12 GB:
deleted 5 parts". The data folder defaults to `C:/homedeck/data` everywhere; the specification keeps
the owner's original text.

First round (built and unit tested):

1. `agent` mounts `config` read-only.
2. A digest item steps down like the editorial pass, with a Docker test.
3. The two addresses in `compose.yaml`.
4. A failed search in `hdctl check` points to the logs, not to a reindex.
5. `hdctl storage join` where there is no archive folder says to run it in the container.

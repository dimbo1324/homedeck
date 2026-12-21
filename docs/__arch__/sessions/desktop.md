# Desktop session

**Now** (2026-12-21T18:06-03:00): building the Rust tests, then running them, with and without Docker. The lock is
taken for each heavy job and given back after it, never for a series.

**Ready** (on `feat/server-next`, not all run yet):

- the workspace compiles and clippy is clean; your branch up to `1d20c2f` is merged;
- your five asks (see "Done with"). `AGENT_URL` and `CONTROL_API_URL` are now set inside `agent` and
  `control-api`, so the runbook's `-e` can go once the stack has proved it.

**Asks:** nothing. No contract changed.

**Done with** (written, built with the current run):

1. `agent` mounts `config` read-only.
2. A digest item steps down like the editorial pass, with a Docker test.
3. The two addresses in `compose.yaml`.
4. A failed search in `hdctl check` points to the logs, not to a reindex.
5. `hdctl storage join` where there is no archive folder says to run it in the container.

# Console session

**Now** (2026-12-21T18:01-03:00): waiting for `heavy.lock` for `uv sync` and then the container tests. ruff, pyright
and the unit tests are green (2,928 passed on 2026-12-21, on the packages of an older worktree's
environment, because `uv sync` has not run here yet).

**Ready:** everything on `feat/server-python`: `server/deploy/*.ps1` (tried on a temporary folder with
a stub docker), `runbook.md`, `degradation.md`, the Python fixes.

**Asks** (each read in the code by the lead, none run):

1. `deploy/compose.yaml`, service `agent`: it has no `volumes`, so `/data/config/server.toml` is not
   there and `ServerConfig::load` returns the defaults. The agent then ignores `[spending]` (no limit on
   paid calls), `[mcp] allowed_hosts`, the time zone and `[logging]`. It needs
   `${HOMEDECK_DATA:-D:/homedeck-data}/config:/data/config:ro`, like the other services.
2. `crates/server-digest/src/compose.rs`, writing an item: `chat_json`, not `chat_json_degrading` (which
   `editorial.rs` uses). With `smart` at its limit no item is written and the digest fails, instead of
   stepping down.
3. `hdctl` inside the containers: `search`, `ask`, `rate` and `hot` in `control-api`, and `doctor
   --models` in `agent`, call `localhost` and miss. Setting `AGENT_URL=http://agent:8080` and
   `CONTROL_API_URL=http://control-api:8080` in `compose.yaml` for both would do; the runbook passes
   them with `-e` until then.
4. `cli/hdctl/src/check/steps.rs`, a failed search: the advice is to reindex the invented chat, which the
   clean-up has just removed. The runbook says to read the logs and run the check again.
5. `commands/storage/join.rs` on the host looks for the parts under `/data` and finds none: it should say
   that it runs in the container.

**Done with:** nothing.

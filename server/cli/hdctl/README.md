# hdctl

The command line of HomeDeck Server (spec 6.13). It talks to the control API with the
`internal_token`, and to the agent for `search`, `ask` and `hot`.

```text
hdctl status
hdctl chats list | add <ref> [--name N --tags a,b --local-only] | remove <ref> | pause [ref] | resume [ref]
hdctl chats set <ref> local_only=true tags=banks,uy lang_hint=es enabled=false name="New name"
hdctl telegram login | logout | dialogs
hdctl search "<query>" [--period "last week"] [--chat @x] [--limit 10]
hdctl ask "<question>" [--period ...] [--chat ...]
hdctl hot [--period day|week|month]
hdctl digest create [--period week] [--target @channel] | list [--status draft] | show <id> | approve <id> | publish <id> | reject <id>
hdctl jobs list | run <name>
hdctl reindex [--chat X] [--from 2026-12-01]
hdctl backup now | list | check [<id>]
hdctl doctor [--models] [--deploy-dir server/deploy] [--json]
hdctl check [--wait 120] [--deploy-dir server/deploy] [--json]
```

## Global options

| Option | Environment | Default |
|---|---|---|
| `--api` | `CONTROL_API_URL` | `http://localhost:8080` |
| `--agent` | `AGENT_URL` | `http://localhost:8090` |
| `--token` | `HDCTL_TOKEN` | the `internal_token` Docker secret, `INTERNAL_TOKEN_FILE` or `INTERNAL_TOKEN` |
| `--token-file` | | |
| `--json` | | print the raw JSON of the answer |

Every request carries `X-Actor: cli` and `X-Channel: cli`; the 2FA password of
`telegram login` is accepted by the control API only on that channel.

## `hdctl doctor`

Looks at the machine and the stack and says what to fix. It needs no token and no running
service: a missing token, a stopped Docker or a service that does not answer are findings, not
crashes. Every result is `ok`, `warning`, `problem` or `not checked`; a warning or a problem always
comes with one sentence saying what to do, and what this place cannot see (a container cannot
see the host's `.env`, ports or Docker) is reported as `not checked`, never as fine.

| Group | What is checked |
|---|---|
| Docker | Docker answers; every container of the chosen profiles exists, runs and is not unhealthy |
| Setup | `.env`, the compose files it names, the LiteLLM config, the data and secrets folders, `server.toml` |
| Secrets | each secret file present, filled, without a byte-order mark or trailing line break (never its content) |
| Model files | the speech models of the transcriber (with the `media` profile) |
| Disk space | free space of every volume the system writes to, against `[storage]` of `server.toml` |
| Ports | the published ports are free or held by this stack |
| API access | the control API answers and takes the token |
| Services | `/healthz` and `/readyz` of every service, naming the dependency that fails |
| Model calls | only with `--models`: one tiny call per alias through LiteLLM |
| Clock | the machine's clock against the stack's, and the time zone of `server.toml` |

Run it in two places: on the host (`hdctl doctor`, from the repository) for Docker, the folders,
the secrets, the ports and the clock; and inside the stack (`docker compose exec control-api hdctl
doctor`) for every service's `/readyz`. `--models` needs LiteLLM's key and address, so run it
where they are: `docker compose exec agent hdctl doctor --models`. `--json` prints the whole
report for a machine. The exit code is 1 when there is at least one problem, else 0.

## `hdctl check`

One command that proves the system works after an update. It runs on the host, from the
repository, because it writes into the archive folder. It writes the invented chat of
`deploy/smoke/invented_archive.py` (eight messages in Russian, Spanish and English, in the
collector's own format, through `homedeck-chats`), waits for the index, searches in the three
languages, asks the agent one question and checks that it cites the invented chat, and removes the
chat again, also when a step fails:

| Step | What it proves |
|---|---|
| Reach the system | the control API answers and takes the token |
| Clear the last run | a chat left by a stopped run is gone, so the index cannot answer from it |
| Write the invented chat | the archive folder is writable and the chat is in the archive's format |
| Wait for the index | the indexer reads the chat (all eight messages in the library's count), within `--wait` seconds |
| Search in Russian, Spanish, English | the agent finds the expected message of the chat |
| Ask the agent | a model answers and cites messages of the invented chat only |
| Clean up | the folder, and the chat's rows in the index, are gone |

The result is one sentence: `All works.`, or `It broke at "<step>": <what>` and `What to do:
<fix>`. A step after the break is `not run`; the cleanup still runs. A missing model key (no
provider key file filled, or the gateway refusing) makes the question `skipped` with the reason,
never a failure. `--json` prints every step. The exit code is 1 when a step failed.

The chat has an id no real chat can have (`server_common::selfcheck`), is not `local_only`, and is
dated 2001, outside every window of the reports and digests. It is removed from the index by
`POST /v1/selfcheck/purge`, which takes no id: the owner's doors only, audited like a cleanup.

## Exit codes

0 success, 1 error (for `doctor`: at least one problem), 2 usage, 3 unauthorized.

Dangerous commands (`chats remove`, `telegram logout`) ask `y/N` on the terminal and then send
`confirm: true`; `--yes` skips the question.

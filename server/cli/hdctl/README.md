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

## Exit codes

0 success, 1 error, 2 usage, 3 unauthorized.

Dangerous commands (`chats remove`, `telegram logout`) ask `y/N` on the terminal and then send
`confirm: true`; `--yes` skips the question.

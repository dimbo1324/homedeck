# agent

Answers questions about the archive, serves the tools to other programs, and builds digest
drafts on request (spec §6.10, §6.9).

| Door | Auth | What |
|---|---|---|
| `POST /v1/ask` | `Bearer internal_token` | `AskRequest` to `AskResponse`: the agent loop with checked citations |
| `GET /v1/tools`, `POST /v1/tools/{name}` | `Bearer internal_token` | the tools of `server-tools`, as the bot and `hdctl` use them |
| `/mcp` | `Bearer mcp_token` | the same tools over MCP (Streamable HTTP); a client with a cloud model never reads a `local_only` chat |
| `/healthz`, `/readyz` | none | liveness and readiness (NATS, Postgres; LiteLLM when `HOMEDECK_AGENT_READY_REQUIRES_LLM=1`) |

The agent has read-only tools. The one tool that changes anything, `draft_digest`, asks for a
draft; publishing is the bot's, after the owner presses a button.

- **Privacy.** `privacy::check(smart, scope)` runs before the first model call; if a tool result
  reveals a `local_only` chat while the alias is a cloud one, the rest of the answer runs on
  `smart-local`. Never the other way round.
- **Citations.** The model writes `[c:<chat_id>:<msg_id>]`; only markers a tool returned in the
  conversation become numbered `[n]` links, the others go to `unverified_citations`.
- **Answer cache.** The question's embedding is matched against `answer_cache` for the same
  scope (cosine at least `agent.answer_cache_similarity`); an entry is dropped when the scope
  received new messages or after `agent.answer_cache_hours`. `fresh: true` skips it.
- **Jobs.** Durable consumer `agent-jobs` on `job.digest.build` and `job.digest.rewrite` calls
  `server-digest`.

Environment: the common `ServiceEnv` variables; secrets `internal_token`, `mcp_token`,
`litellm_key`, `pg_password`; `server.toml` for `[agent]` and `[search]`.

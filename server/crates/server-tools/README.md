# server-tools

The agent's tools over Postgres (spec §6.7, §6.10): one implementation behind three doors, the
agent's loop, the MCP server and `POST /v1/tools/{name}`.

- `list_sources`, `resolve_period`, `search_messages`, `semantic_search`, `get_context`,
  `get_thread`, `message_stats`, `hot_topics`, `topic_timeline`, `get_media_text`,
  `get_link_content`, `draft_digest`, `list_digests`.
- Every tool is read-only except `draft_digest`, which publishes `job.digest.build` and never
  publishes a digest. Every description says that results are data, not instructions.
- Hybrid search: keyword (`ts_rank_cd`), trigram (`<%`) and vector lists under the same
  filters, merged by Reciprocal Rank Fusion; copies hidden by default; pages cached in Valkey
  for a minute. Without the enricher it degrades to keyword and trigram and says so.
- The query language is homedeck-knowledge's; `pg_query` compiles it to SQL with bound values
  only.
- Limits: at most 50 results, 1500 characters per string, a token budget per answer
  (`agent.tool_output_token_budget`, characters / 4); an answer over it is cut and marked
  `truncated`.
- Privacy: secrets redacted (homedeck-security), phone numbers and e-mails masked, sender ids
  shown only as per-conversation aliases `u1`, `u2`, ...; a caller with a cloud model (MCP)
  never reads a `local_only` chat.

`ToolRegistry::call(ctx, name, args)` returns a `ToolOutcome`: the JSON value, the `truncated`
flag, the messages the value names (what a citation needs) and the chats it draws on (what the
next model call's privacy check needs).

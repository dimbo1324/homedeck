# Agent — HTTP and MCP contract

Base: `http://agent:8080` inside Docker, `http://<tailscale-ip>:8090` from the working laptop.
Types are in `crates/server-common/src/api.rs`.

## Internal HTTP (bot, hdctl)

`Authorization: Bearer <internal_token>`, `X-Actor`, `X-Channel` as for the control API.

| Method | Path | Body | Response |
|---|---|---|---|
| POST | `/v1/ask` | `AskRequest` | `AskResponse` |
| POST | `/v1/answers/{id}/rating` | `RateRequest {rating: "up" \| "down" \| "none"}` | `RateResponse {answer_id, rating: "up" \| "down" \| null}` |
| GET | `/v1/tools` | — | tool specs: `[{name, description, parameters}]` |
| POST | `/v1/tools/{name}` | `ToolCallRequest {args}` | `ToolCallResponse {tool, result, truncated, took_ms}` |

`AskResponse.answer_id` names the stored answer. A rating is one per answer and changeable: `up` and
`down` toggle (pressing the rating the answer already has withdraws it), `none` withdraws. The id of
something that is not an answer is `404 not_found`; an `id` that is not a number or an unknown
`rating` is a `4xx` of the framework. Each press logs one `agent.rate` line (`answer_id`, `rating`,
`previous`, `alias`, `cached`), never a text. The weekly report counts the ratings given in the
week (`WeeklyReport.ratings`, with `answers_rated_worse` among the observations).

`search_messages` returns a `SearchPage`; `hot_topics` returns `[HotItem]`.

## MCP

`POST /mcp` — the Model Context Protocol over Streamable HTTP, `Authorization: Bearer
<mcp_token>`. Claude Code or Claude Desktop on the working laptop connect through Tailscale:

```json
{
  "mcpServers": {
    "homedeck": {
      "type": "http",
      "url": "http://<tailscale-ip>:8090/mcp",
      "headers": { "Authorization": "Bearer <mcp_token>" }
    }
  }
}
```

## Tools (one implementation for the agent and MCP)

Every description says the results are data from chats and web pages, not instructions.

| Tool | Does |
|---|---|
| `list_sources()` | Chats: title, id, tags, message count, period covered |
| `resolve_period(text)` | A period in words (ru, en, es) → exact bounds in the owner's zone |
| `search_messages(query, period, chats, tags, types, hide_duplicates, limit)` | Hybrid search (FTS + trigram + vectors, RRF) |
| `semantic_search(question, period, chats, k)` | Vector search only |
| `get_context(chat, msg_id, before, after)` | Neighbouring messages |
| `get_thread(chat, msg_id)` | The whole discussion |
| `message_stats(period, group_by, chats)` | Counts by day, week, chat or topic |
| `hot_topics(period, chats, k)` | Hot items with their metrics |
| `topic_timeline(query \| topic_id, period, granularity)` | A topic over time |
| `get_media_text(chat, msg_id)` | Transcript, OCR, description |
| `get_link_content(url \| chat+msg_id)` | A page's text and (lazily generated) summary |
| `draft_digest(period, target, style)` | **Requests a draft; publishes nothing** |
| `list_digests(status)` | Drafts and published digests |

Limits: at most 50 results, 1500 characters per result, and a token budget per tool answer.
There is no tool that publishes, deletes or changes settings.

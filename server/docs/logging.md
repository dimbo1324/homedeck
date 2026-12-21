# Logging — HomeDeck Server

Every service, Rust or Python, writes the same thing: JSON lines on standard output, one
object per line, in the shape of `contracts/logging/log-line.schema.json`. Docker keeps
them (`json-file`, rotated), Dozzle shows them, `/logs` in the bot and `hdctl` read them.

The goal is that every process of the system can be followed from its logs, and that the
logs can grow later in two directions without changing how they are read:

- **wider**: more processes and more parts of the system named;
- **deeper**: more detail inside each process, switched on where and when it is needed.

## A line

```json
{"ts":"2026-12-20T20:41:07.512903Z","level":"info","service":"indexer","target":"indexer::engine",
 "msg":"finished","trace":"01JFX9K3Q8C4V2…","process":"indexer.chat_sync","chat_id":-1001234567890,
 "outcome":"ok","elapsed_ms":412,"rows":118}
```

| Field | Always | What it is |
|---|---|---|
| `ts` | yes | UTC, RFC 3339, microseconds |
| `level` | yes | `error`, `warn`, `info`, `debug`, `trace` |
| `service` | yes | the service's own name |
| `target` | yes | the module that wrote it; areas select by it |
| `msg` | yes | what happened, in fixed words; `finished` ends a process, `started` begins one |
| `trace` | when known | one id for everything that follows from one cause, across services |
| `process`, `within` | inside a process | the innermost process, and the ones around it (`a > b`) |
| `outcome`, `elapsed_ms`, `error` | on `finished` | how and how fast it ended |
| anything else | — | identifiers, counts, durations, choices |

`msg` never carries a value: values are fields. Two lines about the same thing have the
same `msg`, so they can be counted and searched.

## Processes

A process is a piece of work with a name, a duration and an outcome: a chat synced, a
recording transcribed, a digest built, a request answered, a model called. It writes **one
line when it ends**, however it ends:

| `outcome` | Meaning |
|---|---|
| `ok` | it did its work |
| `skipped` | there was nothing to do (said by the code, not guessed) |
| `retry` | it will be tried again (a bus handler's `Retry`) |
| `failed` | it did not succeed; `error` says why, with identifiers only |
| `unfinished` | it was dropped half-way: shutdown, a cancelled future, a panic |

Names are `<area>.<verb or noun>`: `indexer.chat_sync`, `transcriber.job`, `llm.chat`, `agent.rate`,
`http.request`, `bus.handle`, `gpu.wait`. A process inside another is logged with `within`,
and every line written inside carries the fields of all the processes around it, so a search
for one `chat_id` finds every line about that chat without joining lines.

**Rust:**

```rust
use server_common::logging::{note, observe, skipped};
use server_common::process;

let span = process!("indexer.chat_sync", chat_id);            // info: the owner would ask about it
observe(span, async {
    // …
    note("rows", rows);                                          // a field known only at the end
    Ok::<_, Error>(())
}).await?;

let step = process!(debug, "indexer.part_read", part = %key);   // a step inside it
let item = process!(trace, "indexer.record", msg_id);           // one item of a step
```

`observe` records the outcome from the result: `Ok` is `ok`, `Err` is `failed` (a bus
handler's `Retry` is `retry`), and `skipped()` inside turns an `Ok` into `skipped`. Work
that does not wait uses `observe_sync`. A service's whole `main` is
`logging::service(SERVICE, app::run)`: it installs the logger, follows its settings and
logs how the service ended.

**Python:** the same, in `homedeck_common.logging`. A service's whole `__main__` is
`sys.exit(asyncio.run(service(SERVICE, __version__, run)))`, which installs the logger, follows
`[logging]` and logs `starting`, `stopped` or `stopped by an error`. A process is a context
manager, for `async with` and `with` alike, and `note()` and `skipped()` work as in Rust:

```python
from homedeck_common.logging import note, process, skipped

async with process("vision.job", chat_id=chat_id, msg_id=msg_id, sha256=digest):
    async with process("vision.ocr", level="debug"):    # a step inside it
        text = await recognise(path)
    note("chars", len(text))                              # a field of the closing line
    if not text:
        skipped()
```

A failure is `failed` with `error` (our own exceptions say class and message, a library's only
its class, since it may quote its input); a cancelled block is `unfinished`; an exception with
a `log_outcome` attribute says how it counts (`HandlerRetry` is `retry`). The first argument of
`process` is positional-only, so a field may be called `name`. The bot logs every update that
reaches a handler as `bot.command`, named by the command or the button's action and never by
its words.

Storage in parts adds these processes: `collector.command` with `command=storage_switch` (fields
`part`, `chats`, `files`, `bytes`, `skipped_folders`), `indexer.sealed_check` (debug; `part`,
`pending`), `indexer.part_read` (its `part` is the key with the part's number, `p2:2026-12_001`),
`transcriber.part_resume` and `vision.part_resume` (`ready`, `jobs`), `control.storage_switch`
(`part`; one note per kind), `control.storage_watch` (`went_offline`, `came_back`). A job that
waits for a part ends `skipped` with `waiting=part_offline` and `part`. None carries a path.
### The spending guard's processes

Q73 item 9; every line follows the rules above and carries an alias and counts, never a text.

| Process | Where | Says |
|---|---|---|
| `llm.chat` | every service that calls a model | also `estimated` (the tokens are an estimate: the reply had no usage block) and `fallbacks` (how many models LiteLLM tried first, from `x-litellm-attempted-fallbacks`) |
| `control.spending_watch` | control-api, every minute | `raised` alerts this pass; `skipped` when there was nothing to say |
| `control.alert` | control-api | with `alert=spending_warn`, `spending_limit`, `models_exhausted` or `models_recovered`, like the disk watch's `disk_low` |

A refused paid call is a warning, not a process: `a paid model call was refused` with `alias` and
`reason` (`limit_reached` or `count_unreadable`), and `a refused paid call stepped down to
another model` with `from` and `to` (Python: `alias_from`, `alias_to`) when the alias below took over.
`the day's token count could not be read`, `a reply's tokens could not be counted` and `the model
chain's state could not be noted` say the ledger (Postgres) failed; the reply itself is never lost
to it. The area `llm` selects them too.

### Upkeep processes

Jobs run through `control.job` (`job`, `kind`); the daily ones add their own process and notes.

| Process | Where | Says |
|---|---|---|
| `control.job` with `job=retention` | control-api, daily 03:40 | notes `transcripts`, `figures`, `reports`, `spending`: rows removed per kind; a kind set to 0 in `[retention]` is left alone |
| `control.job` with `job=secrets_check` | control-api, daily 07:30 | `kind=secrets_check`; the work is `control.secret_check` |
| `control.secret_check` | control-api | the daily pass over every secret: names and verdicts only, never a value |
| `bot.token_check` | bot, once a day | `verdict` (`valid`, `rejected`, `unknown`) of the bot's own token, reported to `POST /v1/secrets/bot-token` |
| `bot.whats_new` | bot, at start | `version`, `releases` told to the owners; `skipped` when the version was already announced |
| `control.markdown_export` | control-api, on `POST /v1/export/markdown` and the `markdown_export` job (off by default) | `written`, `unchanged`, `failed` notes; a failed note is a warning with its folder and file name, never its text |
| `control.alert` | control-api | with `alert=secret_invalid`, `secret_recovered` or `secret_expiring` (details: `subject`, `secret`, the secret's name) |

## What of a line is kept as figures

Q72 item 5, Q73 items 1 and 11. The nightly log archive reads each container's lines of the
window since its watermark. A `finished` line is, besides going into the archive, added to the
table `process_figures`; every other line adds nothing. The sums and the watermark move in one
transaction (`reports::store::commit_window`), so a window read again after a failed run is
counted once, and a window never counted cannot be skipped.

One row per UTC day of the line (the day Docker stamped it with), service (the container it came
from, never the line's own `service` field), process, label and outcome (`ok`, `skipped`,
`retry`, `failed`, `unfinished`). A row holds only numbers:

- `count`, `total_ms`, `max_ms` and `buckets`, the runs per duration bucket (upper bounds 10,
  25, 50, 100, 250, 500 ms, 1, 2.5, 5, 10, 30, 60 s, 5, 15, 60 min, and one for everything
  slower). A percentile is read from the buckets, so it is never below the truth and above it by
  less than one bucket's width; buckets add up across days, which a stored percentile would not;
- `tokens_in` and `tokens_out` (`prompt_tokens`, `completion_tokens`), `events`, `bytes`,
  `chars` and `row_count` (`rows`): the counts of the line, zero when it has none.

The only text that reaches a row is the `label`: of a few processes, fields that hold a fixed
word of the code, each cut to 40 characters and cleaned to letters, digits and `_-.:/{}`:
`tools.call` (`tool`), `bot.command` (`kind`, `name`, `preset`), `llm.chat` (`alias`, `model`),
`control.job` (`job`), `control.report` (`kind`), `control.alert` (`alert`), `http.request`
(`route`). A `failed` or `retry` line also adds `error=<kind>`: the words of the error before its
first `:` or `(`, at most five, lowercased, digit runs replaced by `#`. Nothing else of a line
is kept: no message, name, path, query or identifier of a chat.

How long: the figures are kept for ever (no job deletes a row; a day of a system is a few
hundred rows). The weekly report reads the last 35 days and calls the history "enough" from 10
distinct days; the morning report reads the last day and today. The reports themselves are kept
as the newest 60 of each kind in `system_reports`. The sizes and free space the disk watch
samples (`storage_samples`, one value per subject per UTC day, the last written that day) are
kept for ever too. The lines themselves are in the log archive and follow `backup.keep_logs`.

## The trace

A trace id is made where work begins — an HTTP request without one, a scheduled job, a pass
over the archive — and travels:

- in the `Homedeck-Trace` header of every event published on the bus; a consumer takes it
  from the message and works under it;
- in the `X-Homedeck-Trace` header of every HTTP request between services, and back in the
  response.

So a message read by the collector, indexed, transcribed, embedded and summarised for a
digest can be followed across five services by one id. A received id that does not look like
one (letters, digits, `-`, `_`, at most 64) is replaced, so a header cannot carry text into
the logs.

## How much is logged

`[logging]` in `server.toml`. Every service reads it at start and again every 15 seconds, so
a change needs no restart:

```toml
[logging]
level = "info"          # everything: off | error | warn | info | debug | trace
starts = false          # also a line when a process starts (for something that seems to hang)

[logging.services]      # deeper for one service
indexer = "debug"

[logging.areas]         # deeper for one part, in every service
bus = "debug"           # every message handled, every event published
llm = "debug"
"server_tools::search" = "trace"   # or any module path
```

| Level | What it adds |
|---|---|
| `info` | each process an owner would ask about, once, when it ends; a summary per minute of each busy consumer; warnings and errors |
| `debug` | the steps inside those processes; single messages on the bus |
| `trace` | every item a step handles; health probes |

Areas (`settings.rs`, `AREAS`): `bus`, `db`, `digest`, `gpu`, `http`, `llm`, `privacy`,
`search`, `telegram`, `tools`. Libraries (`sqlx`, `hyper`, `async_nats`, …) are at `warn`
unless an area names them. An unknown area is reported once and ignored. `RUST_LOG` (or
`LOG_LEVEL` for Python, which also reads `RUST_LOG`), when set, overrides the file and pins the level: for a one-off
debugging session, not for normal running.

## Privacy

The rule is older than this document and stays absolute: **no message text, name, username
of a member, phone number, login code, password, invitation hash or token in a log line** —
not in `msg`, not in a field, not in an error. Log identifiers: `chat_id`, `msg_id`,
`sha256`, `url_hash`, counts, durations, the model alias.

Under that rule is a safety net (`contracts/logging/guard.json`, applied by both languages):

- a field named like `text`, `body`, `phone`, `code`, `password`, `token`, `invite`, … has
  its value replaced by `<redacted>`, whatever its case;
- a bearer token, a bot token, a `t.me/+…` invitation and a password inside a URL are cut out
  of any string;
- a string longer than 500 characters is cut.

HTTP requests are logged by the route's pattern (`/v1/chats/{reference}`), never by the path
or the query. A panic is logged by its location only: its message may quote data.

## Making it wider or deeper

- **A new process**: name it `<area>.<verb>`, choose its level by who would ask about it, and
  wrap it with `observe`. Prefer a field to a word in `msg`.
- **A new area**: add it to `AREAS` (Rust) and `AREAS` (Python), with the modules it selects.
- **A new field name that may carry private data**: add it to `guard.json`; both languages'
  tests compare their lists with that file.
- **Another place for the lines** (files, Loki, OpenTelemetry): a new `Sink` beside `Stdout`;
  the line format stays.

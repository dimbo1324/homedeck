# Runbook — HomeDeck Server

What to do when something is wrong, in the order to try it. Every command here exists; the
paths are the defaults of `deploy/setup.ps1` and `deploy/.env.example`.

Conventions used below:

- `compose` means `docker compose` run in `server/deploy` (the folder with `.env`, which
  holds `COMPOSE_PROFILES`, `HOMEDECK_DATA` and `HOMEDECK_SECRETS`).
- `hdctl` means `docker compose exec control-api hdctl …`: the command line lives in the
  control API's image, where the internal token already is.
- On the host (`doctor`, `check`) `hdctl` is `cargo run -p hdctl --`, run anywhere below
  `server\`, or the built binary. If `TAILSCALE_IP` in `.env` is not `127.0.0.1`, add
  `--api http://<TAILSCALE_IP>:8080 --agent http://<TAILSCALE_IP>:8090`.
- `<data>` is `HOMEDECK_DATA` (default `C:\homedeck\data`), `<secrets>` is `HOMEDECK_SECRETS`
  (default `C:\homedeck\secrets`).
- Bot commands (`/status`, `/menu`, …) work only for the owner; `/menu` offers all of them as
  buttons.

## Start, stop, update, look

```powershell
cd server\deploy
docker compose up -d --build        # start (or update after a pull); builds what changed
docker compose ps                   # what runs, and which container is unhealthy
docker compose stop                 # stop everything, keep the data
docker compose up -d <service>      # start or recreate one service
docker compose logs --tail 100 <service>      # the last lines of one service
docker compose logs -f --tail 100 <service>  # and follow it
```

- **Never `docker compose down -v`**: `-v` deletes the volumes (Postgres, the Telegram
  session, the bus). `docker compose down` without it is safe.
- **Update**: `git pull`, then `docker compose up -d --build`. Database migrations run when the
  control API starts. After it, `/status` should show every service `🟢`.
- **Logs**: in the bot, `/logs <service> [N]` (or `/menu` → «🛠 Обслуживание» → «📜 Лог сервиса»); in a
  browser, Dozzle at `http://<TAILSCALE_IP>:8888`. Both need the profile `ops`. The `/status` view is the
  fastest check of the whole system. How the lines read: `logging.md`.
- Services whose logs the bot may show: collector, indexer, control-api, agent, analytics,
  transcriber, enricher, vision, linker, bot, litellm, ollama, nats, valkey, postgres.

## Check everything: `hdctl doctor`

The first thing to run when something is wrong and the cause is not clear. It looks at Docker,
the `.env` and compose files, the secret files, the speech model files, free disk space, the
published ports, the API token, `/healthz` and `/readyz` of every service and the clock, and
prints what to fix under each problem. It needs no token and no running service.

```powershell
cd server\deploy
cargo run -p hdctl -- doctor      # on the host: Docker, folders, secrets, ports, clock
docker compose exec control-api hdctl doctor     # inside: /readyz of every service but the linker
docker compose exec agent hdctl doctor --models  # one tiny call per model alias
```

Reading it:

- **`problem`** has a sentence under it saying what to do; do those first, from the top. The
  command exits with 1 while any problem is left, so it can also gate a script.
- **`warning`** works but will hurt later (a disk under 10 % free, a secret file ending with a
  line break, a container still starting).
- **`not checked`** is a gap, not a pass: the place `hdctl` runs in cannot see it. A container
  cannot see the host's `.env`, ports or Docker; the host cannot ask services that publish no
  port. Run it in the other place to fill the gap.
- A secret is judged by its file only (present, filled, no byte-order mark), never printed; the
  report carries no key, token or message text. `--models` makes one call of a few tokens per
  alias and drops what comes back.
- `Clock skew` over a few seconds means the Docker machine's clock drifted (usual after the laptop
  slept): `w32tm /resync` as administrator, then restart Docker Desktop.

## Prove it works after an update: `hdctl check`

After `git pull` and `docker compose up -d --build`, run this on the host, from the repository
(it writes into the archive folder, which a container mounts read-only):

```powershell
cargo run -p hdctl -- check                 # from server\deploy
cargo run -p hdctl -- check --wait 300      # a slow machine: wait longer for the index
```

It writes an invented chat, waits until the indexer has read it, searches it in Russian, Spanish and
English, asks the agent one question, checks that the answer cites the invented chat, and removes the
chat again. The last line is either `All works.` or `It broke at "<step>"` with what to do. Reading it:

- **A step after the break shows `not run`**; fix the first break and run it again. The cleanup runs
  after a break too, so the archive and the index are left as they were.
- **`skipped` is not a failure.** The question to the agent is skipped, with the reason, when no
  provider key file in the secrets folder is filled or the model gateway refuses (a refused key, a
  spent quota). `doctor --models` (above) says which. Without the profile `ai` the searches are
  skipped too.
- **`Wait for the index` breaks**: the message names the indexer's state. `docker compose ps indexer`,
  then its log. A slow machine needs `--wait 300`.
- **A search breaks while the index is fine**: read `docker compose logs --tail 50 indexer agent`,
  then run the check again. (A reindex of the invented chat does nothing: it is already removed.)
- **`Clean up` breaks**: run `hdctl check` again; it begins by clearing what is left. By hand: delete the
  folder `homedeck_selfcheck_-9000000000000001` from `<data>\archive` (with storage parts: from the
  `archive` folder of the part written to), nothing else, then the next `check` purges the index.
- The invented chat is dated 2001 so that no report, digest or hot-topic window counts it while it
  exists; the empty month tables of 2001 stay in the database. Its link to `example.org` may be
  fetched once by the linker. Everything it adds is removed by `POST /v1/selfcheck/purge`, which
  only the owner's doors (the bot and `hdctl`) may call and which is audited.
- The agent's question is limited to that chat and skips the answer cache, so a real model answers; it
  costs a few thousand tokens of one provider each time.

## The bot is silent

1. Is it running? `docker compose ps bot`. If not, `docker compose up -d bot`.
2. `docker compose logs --tail 50 bot`.
   - `owner.telegram_ids is empty` — set it in `<data>\config\server.toml`, then
     `docker compose restart bot`.
   - Telegram refuses the token — it is wrong or was revoked: see "Change a token or a key".
   - It restarts in a loop — see "A service keeps restarting".
3. Does the bot answer to anyone? A stranger gets no reply by design. Check that you write
   from the account whose id is in `owner.telegram_ids` (a new install has the example
   `123456789` there). After changing it: `docker compose restart bot`.
4. The bot answers but a command fails with «Сервер недоступен.»: the control API is down.
   `docker compose ps control-api`, then its logs.
5. Postgres, NATS or Valkey unhealthy: `docker compose ps`, start with the one that is not
   `healthy`; the bot and every other service wait for them.

## A disk is full

The disk watch looks at every volume behind the data folders every ten minutes and the bot
tells you before it comes to this. There are two thresholds in `[storage]` of `server.toml`,
in percent of the volume's size: `warn_free_percent` (default 10) and `critical_free_percent`
(default 5); `0 < critical < warn <= 50`.

What the bot says, in Russian: **"Мало места на диске"** (a warning) below the first threshold,
**"Почти нет места на диске"** (critical) below the second. The message names the volume's free
space and the threshold, what is kept on it (archive, backups, exports...), how much each of
those folders takes (measured once a day, so a fresh install says that the sizes are not measured
yet) and what can be freed. It speaks once, not at every pass:

- a warning that turns critical is said again at once;
- the same level is repeated after 24 hours if it still holds;
- it stops, and speaks again only on a new fall, once the volume is 2 points above the warning
  threshold; a critical one that has risen above the critical threshold by 2 points is quietly
  downgraded to a warning;
- on the archive disk, while the collector's own guard says the disk is below its low
  watermark, the watch stays silent: the collector has spoken already.

**Below 15 GB free the collector deletes old archive files by itself.** On the archive's disk, below
`low_watermark_gb` (15) of `<data>\config\telegram.json`, it stops media and history downloads, then
deletes the oldest month files of the chats until `high_watermark_gb` (17) are free; the newest
`protect_recent_days` (30) are never touched. The deleted messages leave the search too. New messages
go on being collected. On a small disk lower both watermarks (the high one must stay above the low
one) **before the first start**, or keep the data on a disk with room; then
`docker compose restart collector`.

The morning report lists a volume below a threshold among its reasons, and the weekly report
forecasts when each volume would fill at the rate of the last weeks.

`/status` shows the free space of the data disk. Free it in this order, the safest first:

1. **Docker's own data** (images, build cache): `docker system df`, then
   `docker image prune` and `docker builder prune`. Docker Desktop keeps its disk image on the
   system drive; if that drive is the full one, this is where the space is.
2. **Old backups** in `<data>\backups\postgres`: delete the oldest by hand. Before deleting
   anything, read `backups.md`.
3. **Trim the archive** — irreversible: `/trim <percent> [chat]` (or `/menu` → «🛠 Обслуживание»
   → «✂️ Урезать архив», all chats). It asks for a confirmation and removes the oldest records from the disk.
4. **Move the data folder** to a bigger disk: stop everything, copy `<data>`, set
   `HOMEDECK_DATA` in `deploy\.env`, `docker compose up -d`.

Logs rotate by themselves (`json-file`, 20 MB × 5 per container); they do not fill a disk.

## Telegram limits the collection, or signs the session out

- **FloodWait.** Telegram asks the collector to wait. `/status` lists the chats and the
  seconds. The collector waits that long by itself and goes on; nothing needs restarting, and
  restarting only costs the wait again. If it happens every day, fewer chats collected at once
  helps: `/pause <chat>` for the least important.
- **The session is signed out** (`/status` shows the collector in state `need_login`): sign in again, with `/login` in the bot (the phone, then the code
  **typed with spaces**, `1 2 3 4 5`), or on the server
  `hdctl telegram login`, which also asks for the 2FA password the bot never asks.
- **A chat does not collect**: `/chats` marks paused chats `⏸`; `/resume <chat>` continues. A
  chat the account left or was removed from shows an error in `/status`.

## Change a token or a key

Each secret is one file in `<secrets>`, one line, no trailing spaces. Change the file, then
recreate the services that read it (a plain `restart` may keep the old value):

| Secret file | Read by | After the change |
|---|---|---|
| `bot_token.txt` (from @BotFather) | bot | `docker compose up -d --force-recreate bot` |
| `tg_api_id.txt`, `tg_api_hash.txt` | collector | `docker compose up -d --force-recreate collector`, then sign in again |
| `gemini_api_key.txt`, `groq_api_key.txt`, `openrouter_api_key.txt`, `mistral_api_key.txt` | litellm | `docker compose up -d --force-recreate litellm` |
| `internal_token.txt`, `nats_password.txt`, `nats_linker_password.txt`, `litellm_key.txt`, `pg_password.txt` | several services | `docker compose up -d --force-recreate` (the whole stack); do not change `pg_password.txt` of an existing database without changing it in Postgres too |
| `mcp_token.txt` | agent | `docker compose up -d --force-recreate agent` |

### A secret stops being valid

The daily `secrets_check` job (07:30) asks each service whether its key is still accepted, and the
bot checks its own token. When one that worked is refused you get one alert `secret_invalid` naming it (never
its value); it is not repeated while the secret stays bad. A key that never worked raises nothing,
because a provider you do not use may stay empty: after pasting a key, look at it with step 1 or with
`docker compose exec agent hdctl doctor --models`. A refused bot token cannot be announced
in Telegram, the bot being the messenger: its log shows it. Then:

1. `GET /v1/secrets` lists the secrets that can be checked (bot token, Telegram session, the four
   provider keys) with verdict and since when, never a value:
   `docker compose exec control-api sh -c 'curl -sS -H Authorization:\ Bearer\ $(cat /run/secrets/internal_token) -H X-Actor:cli http://localhost:8080/v1/secrets'`
2. Issue a new key at the provider (BotFather, the model provider, my.telegram.org), write it to
   the one file of that secret in `<secrets>`, and recreate the service named in the table above.
3. The next daily check says `secret_recovered` once; run `hdctl jobs run secrets_check` to not wait.

`secret_expiring` is the reminder for a date you put in `[secrets] expires` of `server.toml`: a
warning `[secrets] warn_days` ahead (info) and one when the date has passed. It says nothing about
whether the key still works. A verdict `unknown` (no network, the provider down) raises nothing.

A secret that was shown anywhere (a screenshot, a chat) is compromised: change it, do not just
delete the message.

## Answers got worse, or the free models ran out

The bot says "Бесплатные модели … исчерпаны" (alert `models_exhausted`), or answers are thinner
than usual. Behind each alias LiteLLM tries a list of free models in turn (`router_settings.fallbacks`
in the file of `deploy/litellm` that `LITELLM_CONFIG` in `.env` names: `config.cloud.yaml`, or
`config.yaml` with a local model); when the first ones hit their per-minute or per-day limits, the
answer comes from a weaker one, or from none.

1. `/spending` (or `hdctl spending`): the *Цепочки моделей* block says `degraded` (answers come from
   the weaker models) or `exhausted` (no model answered), with today's counts. The bot says it
   once per day per alias, and says one line when a clean answer follows.
2. `docker compose logs --tail 100 litellm`: which provider answers 429 (rate limit) and which
   a key problem (401/403): see "Change a token or a key".
3. Usually it passes by itself: the free tiers reset every minute or day. Meanwhile ask less, or
   wait. A digest for which no model wrote any item fails, a link summary is skipped; the log
   says so.
4. If it keeps happening, add a provider to the chain in that file (`docker compose up -d
   --force-recreate litellm`) or lower `rpm` of the first model so LiteLLM spreads the load
   sooner. A paid model at the end of the chain is the owner's choice: first list the chain's
   alias (`smart` or `small`, no other cloud name is accepted) in `[spending] paid_aliases` and give
   it a limit (`daily_tokens`). The limit counts the whole chain, free models included.
5. When `exhausted_after_fallbacks` (default 2) is too early or too late for the length of your
   chain, change it in `[spending]`; it only decides when a reply counts as a worse answer.

## The daily token limit is reached

The bot says "Дневной лимит токенов модели … исчерпан" (alert `spending_limit`, preceded by
`spending_warn` at `warn_percent`). From then until the counting day changes, a call to that paid
alias is refused:

- on a machine with a local model, the call goes to the local twin (`smart-local`,
  `local-small`) instead: slower, answers may be thinner;
- without one, a `smart` call goes to the free `small` chain;
- when `small` is itself paid and at its limit, the step is skipped and says why: the agent answers with an error naming the
  limit, a digest keeps its score order and drops the editorial pass, a link keeps no summary, a
  picture is stored without a description (status in the `error` column of its media row).

A `local_only` chat is never affected: it only ever reaches the local model.

What is counted: the tokens a reply reports (a reply without a usage block is counted by an
estimate and marked as one), against the alias the caller asked for, even when LiteLLM fell back
to another model of the chain (that model is named in `/spending`), and also when LiteLLM's own
cache returned the answer (it repeats the original usage). So the count errs on the high side,
never the low one; the limit is per alias, not per provider.

1. `/spending`: tokens per alias against the limit, the models that answered, how many calls were
   refused, and how many replies were counted by an estimate (no usage block in the reply).
2. To go on today: raise the number in `<data>\config\server.toml` (`[spending] daily_tokens` or
   `[spending.limits]`, `0` means no limit), then recreate what reads it:
   `docker compose up -d --force-recreate agent control-api enricher vision`. Services read the
   file at start, so the new limit counts from then on; the tokens already used stay counted.
3. The day changes at midnight of `[spending] day_zone` (`utc` by default, as the reports; `owner`
   or an IANA name otherwise).
4. The count could not be read (Postgres down): a limited call is refused, on purpose, since
   guessing "fine" is the one mistake that costs money. Fix Postgres first; free aliases and local
   models carry on.
5. "Cleanup > database" also empties the counts (`model_spending`), which starts today's tokens
   from zero: do not use it to get around a limit you meant to keep.

## A service keeps restarting

1. `docker compose ps`: the `Restarting` or `unhealthy` one.
2. `docker compose logs --tail 100 <service>` (the same text is `/logs <service> 100` in the
   bot when the control API is up). The last `failed` or `error` line says why; lines carry
   identifiers, never message text.
3. Usual causes:
   - a secret file is empty or missing in `<secrets>` (`bot_token.txt` and `tg_api_*` are filled
     by hand — `setup.ps1` lists them);
   - `server.toml` does not parse: the service names the key;
   - Postgres or NATS is not `healthy` yet: wait, or look at their logs;
   - out of memory: `docker stats --no-stream`; lower `PG_SHARED_BUFFERS` in `deploy\.env`, or
     leave the profiles `media` and `local-llm` out of `COMPOSE_PROFILES`. Stop those services
     first (`docker compose stop transcriber vision linker ollama`); without `local-llm` also set
     `HOMEDECK_LOCAL_MODEL=off` and `LITELLM_CONFIG=config.cloud.yaml`.
4. After the fix: `docker compose up -d <service>`.

## The search finds nothing

1. Does the archive have the messages? `/chats`, then the chat's button, shows its count. No messages:
   see "Messages stop arriving".
2. Are they indexed? `/status` lists the queues of the indexer and the enricher: a growing
   «ждут N» means they are still working, wait; stuck at one number means a service is down
   (`docker compose ps`).
3. Is the period the problem? `/search words` without a period; "last week" is read in the
   timezone of `server.toml`.
4. Rebuild the index from the archive: `hdctl reindex` (all chats) or
   `hdctl reindex --chat <reference> --from 2026-12-01`. The archive on disk is the source of
   truth; the index is derived.
5. Check the same search from the command line: `hdctl search "words" --period "last week"`.

## Messages stop arriving

1. `/status`: the collector's state and the last contact time of the chats.
2. `/chats`: a `⏸` chat is paused; the whole collector may be paused too (`/resume` with no
   argument continues everything).
3. FloodWait or a signed-out session: see the section above.
4. The collector is down: `docker compose ps collector`, its logs.
5. The disk is full: new messages cannot be written; free space first (see "A disk is full"). Media
   and history downloads stop earlier, below the low watermark.
6. Messages arrive in the archive but not in the search: see "The search finds nothing".

## Storage in parts: adding a disk, a disk pulled out

Design: `docs/storage-parts.md`. `hdctl storage list` shows the parts and whether each disk is
there; `/storage` in the bot shows the same.

**The disk is full: add a disk.** Plug it in, then on the host, from the repository root:

1. `powershell -ExecutionPolicy Bypass -File server\deploy\storage.ps1 add -Path E:\homedeck-part-2`.
   It lists every path it will create and asks; it creates the part's folders and `part.json`,
   attaches the part (not yet written to), writes `compose.storage.yaml` and recreates the
   containers (collection pauses for about a minute).
2. `docker compose exec control-api hdctl storage switch 2` (or «Писать в часть 2» in `/storage`). It
   shows a plan and asks. Backups and exports go to the new part from the next write; the archive
   is copied for the recent months of every chat, and collection goes on there from where it
   stopped. Nothing already written is moved or deleted.
3. `hdctl storage list` shows part 2 as the one written to. The old disk is now read only.

If the switch answers `timeout`, the collector may still be copying and writes the registry
itself when it ends: wait, then look at `hdctl storage list`; do not run it again at once.

**A disk was pulled out (or died).** The containers that mounted it do not start
(`mkdir E:\homedeck-part-2: The system cannot find the path specified`). If the disk is there and only
the folder is gone, they do start, over an empty folder Docker makes: the part counts as away. In both
cases, on the host run
`storage.ps1 refresh`: it leaves the missing part out of `compose.storage.yaml` and starts
everything. Search, answers and digests go on, since they live in Postgres. What waits: media
not yet transcribed or described (rows `deferred`, reason `part_offline`, taken up again by
themselves when the disk is back), a full reindex, old backups. Nothing is deleted because a
disk is missing. Plug it back in and run `refresh` again, or `attach -Number 2 -Path F:\...` (the part's number) when
the drive letter changed. If the part was the one written to, collection stops with the status
`part_offline` until it is back or until you switch to another part.

**Unplugging on purpose.** `storage.ps1 detach -Number 2` (refused for a part that is written to, and for part 1, whose disk
also holds the settings).

**One archive out of all the parts.** `hdctl storage join --to /data/exports/joined` (a new or
empty folder; on Windows it appears as `<data>\exports\joined`) writes an ordinary archive that
homedeck's desktop opens; the parts are never changed.

The database lives in Docker's disk image and cannot continue on a second Windows disk by
itself: Docker Desktop, Settings, Resources, Disk image location moves it as a whole (take a
backup first: `hdctl backup now`).

## Look deeper into one service

How much is logged is `[logging]` in `<data>\config\server.toml`. Services re-read it every
15 seconds, so there is no restart:

```toml
[logging]
level = "info"

[logging.services]
indexer = "debug"          # one service deeper

[logging.areas]
llm = "debug"              # one part, in every service
```

Levels: `off`, `error`, `warn`, `info`, `debug`, `trace`; `starts = true` adds a line when
each process begins, for something that seems to hang. Watch the result with
`docker compose logs -f --tail 100 <service>`. Put the setting back when done: `debug` and
`trace` write much more. Do not set `RUST_LOG` or `LOG_LEVEL` in `deploy\.env` for this: they
pin every service and ignore the file.

## Backups and restore

How a backup is made, where it goes and how to restore it: [backups.md](backups.md). A backup
can be started now with `hdctl backup now`.

## Cleanup (remove data)

Owner's button only: `/cleanup` in the bot (or `/menu` → «🛠 Обслуживание» → «🧹 Очистка данных») or `hdctl cleanup --logs --backups
...`. Targets: `database`, `logs`, `backups`, `archive`, `exports`, in any combination. First a plan
(what goes, what stays, what it means) and a token valid ten minutes; then the confirmation. Removing
all five also needs the typed phrase `УДАЛИТЬ ВСЁ`. Refused while a backup or a restore check runs.

- `database` empties every data table (the chat library, settings, schedules, migrations and the audit
  log stay) and purges the data streams; alone, it is rebuilt from the archive by the indexer.
- `archive` is deleted by the collector (the control API mounts it read-only): it stops, removes the
  chat folders, starts again, and collection begins anew. When the database stays, its link to the
  archive is cut first (`archive_progress`, `archive_state`, `messages.archive_part`).
- `logs` removes the log archives and moves the archive watermark to now. Docker's own rotated log
  files cannot be removed from here.
- A step that fails does not stop the others; the alert and the result name which failed and why.

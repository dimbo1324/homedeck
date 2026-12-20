# homedeck-bot

The owner's Telegram bot (aiogram 3, long polling; spec §6.12 and §6.11 steps 7-11).

- **Access.** Only `owner.telegram_ids` of `server.toml`; anyone else gets silence and one
  `stranger` audit record per minute. Private chats only.
- **Commands.** `/status /chats /add /pause /resume /search /ask /hot /digest /digests /jobs
  /media /usage /interests /login /logout /trim /logs /settings /cancel /help`. Everything goes
  through the control API and the agent as actor `tg:<id>`, channel `bot`.
- **Confirmations.** Deleting a chat, trimming, logging out, switching digests to `auto` and
  dropping `local_only` need a button pressed within 60 s (`confirm:<token>` in Valkey); only
  then is `"confirm": true` sent.
- **Digests.** Consumer `bot-digest`: a draft is previewed to every owner with the buttons
  Publish, Rewrite, Remove item N, Edit text, Reject and thumbs per item. An approved digest is
  posted to its channel (HTML, parts in order; more than one part becomes a short post plus a
  Telegraph page). Publishing is idempotent: status is read first, progress is kept in Valkey, a
  lock prevents two at once. In `auto` mode the approval's `publish_at` is honoured by a
  scheduler over a Valkey sorted set.
- **Alerts.** Consumer `bot-alert`; repeats of one alert within 5 minutes collapse.
- **Login.** The phone and the code pass through to the control API only; the code must be typed
  with separators (`1 2 3 4 5`). The 2FA password is never asked: use `hdctl telegram login`.

Start: `python -m homedeck_bot` (secrets `bot_token`, `internal_token`, `pg_password`,
`nats_password`; `VALKEY_URL`, `CONTROL_API_URL`, `AGENT_URL`, `NATS_URL`, `PG*`). Health on
`HOMEDECK_HTTP_ADDR`. All strings the owner sees are in `homedeck_bot/texts.py` (Russian).

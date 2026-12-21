# collector

`homedeck-telegram` as a daemon (spec §6.1). It archives the chats of `chats.toml` into the
JSONL archive, answers `ctl.collector.<command>` over core NATS, and publishes
`evt.collector.status` (on change, and at least every 10 s) and alerts (`flood_wait` over ten
minutes, `no_access`, `disk_high`, `disk_freed`, `login`) on `evt.alert.*`.

- **Never writes to Telegram** (invariant I11) and never logs a phone number, a code, a password
  or a message: commands are logged by name and actor only.
- **Stays up while not signed in.** Without `tg_api_id` and `tg_api_hash`, or with a damaged
  `telegram.json`, it reports `not_configured` or `error` through the status and retries every 30 s.
  Signing in goes through the `login_*` commands (code digits only; the password only from `hdctl`).
- **Settings** are `telegram.json` laid over the server's defaults (names off, media on for voice,
  video notes, photos, documents and audio up to 20 MB, one parallel backfill, recheck at 04:00
  Montevideo); `collector.enabled` is always on. `tg_api_id`, when present as a secret, overrides the file.
- The Telegram session is `<HOMEDECK_SESSION_DIR>/session.sqlite`, on a volume of its own.
- `/healthz` and `/readyz` (NATS, Postgres, collector not in the `error` state); heartbeat to Postgres.
- On SIGTERM the facade flushes its buffers and releases the archive lock within the grace period.

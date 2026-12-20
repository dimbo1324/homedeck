# indexer

Reads the JSONL archive the collector writes and fills Postgres (spec §6.2). It never writes
to the archive and never takes its lock.

- **Polling** every `INDEXER_POLL_SECONDS` (15): chats whose `state.json` (names and chunk
  accounting) changed are synced; every `INDEXER_SWEEP_SECONDS` (300) all chats are looked at.
- **Per part** the mark in `archive_progress` (bytes, records, CRC of the first and last 4 KiB)
  decides: new lines are read from the offset; a part that shrank or whose ends changed is read
  again whole, and rows it no longer holds are dropped; a part that vanished (trim) loses its rows.
  A chat with a commit journal is left for the next pass.
- **Per batch** (`INDEXER_BATCH_RECORDS`, 500 lines): rows are upserted in one transaction
  (multi-row), then `msg.*`, `media.<type>` and `link.found` are published with deterministic
  ids, and only then does `archive_progress` advance. A crash repeats the batch harmlessly.
- **Level 0**: language, `text_hash`, SimHash, URLs (normalised, hashed; `t.me` links to archive
  chats are linked internally), SHA-256 of saved media.
- **ENRICH consumer** (`indexer-enrich`): stores `enrich.done.link` in `links` and rebuilds
  `aux_text` and `tsv` of the affected messages.
- **JOBS consumer** (`indexer-jobs`): `job.reindex` resets progress for a chat or from a month;
  `job.reconcile` compares `state.json` chunks with the database and resets disagreeing parts.
- `/healthz`, `/readyz` (NATS, Postgres); heartbeat to Postgres; on SIGTERM the current batch finishes.

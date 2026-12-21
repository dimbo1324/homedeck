# Backups — HomeDeck Server

Two kinds, both zip volumes of at most `[backup] max_volume_bytes` (default 4 000 000 000), so a
volume can be sent through Telegram. Each volume is an ordinary zip that opens alone.

```text
backups/postgres/<YYYY-MM-DDTHH-MM-SSZ>/
    homedeck-db-<stamp>-001.zip, -002.zip, …
    manifest.json
backups/logs/<stamp>/
    homedeck-logs-<stamp>-001.zip, …      <service>/<from>_<to>.jsonl inside
    manifest.json
```

Inside a database volume: `schema/pre-data.dump`, `data/<schema>.<table>.dump`,
`data/<schema>.<table>.<n>.copy` (a table too large for one piece), `schema/sequences.dump`,
`schema/post-data.dump`, and `volume.json` (backup id, volume number, its pieces with SHA-256 and
rows). `manifest.json` lists all volumes in order (size, SHA-256, pieces), the rows of every table
at the snapshot, the schema version, the server version and the start and end time.

**With storage in several parts** (`storage-parts.md`): a new backup goes to the part that is active
for backups, whole: a set never spans two parts. Lists, checks, pruning and the monthly restore
drill read the sets of every part that is online; those of a detached part are not listed, counted
or pruned until it is back. Part 1 has them under `backups/`, part *n* under `backups/` of its own
folder.

## How it is made

- One exported snapshot (`pg_export_snapshot()` in a held REPEATABLE READ transaction) is given to
  every `pg_dump --snapshot=`; row counts and `COPY` pieces are read in the same transaction.
- A piece is a `pg_dump -Fc` file: schema before data, each table (each monthly partition of
  `messages` is a table), the sequences, schema after data. Pieces are stored in the zip as they
  are (already compressed); `.copy` and `.jsonl` pieces are deflated.
- A table whose estimated size passes the piece cap, or whose dump came out above it, is read as
  `COPY (SELECT cols FROM t WHERE ctid >= '(a,0)' AND ctid < '(b,0)') TO STDOUT` by ranges of heap
  blocks. Blocks partition the visible rows exactly, with no key needed. A range that comes out
  above the cap is halved and read again; sizes then adapt to the measured bytes per block. Each
  `.copy` piece names its own `load` statement in `volume.json`. The sum of rows must equal the
  snapshot's count, or the backup fails.
- Pieces are made one at a time in `<stamp>.partial/tmp`; volumes are `.partial` until closed; the
  folder is renamed only after `manifest.json` is written. A failed or cancelled backup leaves no
  half set (a crash's leftovers are removed by the next run).
- Where the platform reports free space, a backup needing more than the free space (the tables'
  data, an upper bound) is refused with the existing `backup_failed` alert.
- Logs: for every compose container, the lines since the watermark
  (`settings` key `backup.log_archive_until`, moved only after the archive is written). A line that is
  a JSON object is kept as is; any other line becomes `{"ts":…,"raw":…}`. `DOCKER_PROXY_URL` set to
  nothing: skipped. Kept for ever unless `[retention] log_archives` (else `[backup] keep_logs`) is above 0. Database backups: `[retention] backups` (else `[backup] keep`, 14).
  Backups of the earlier `.dump` format are not touched.

## Checking

`hdctl backup list`, `hdctl backup check [<id>]`, `POST /v1/backup/check`, and the monthly job
`backup_check` (1st, 04:00 owner time). It verifies every SHA-256, restores all pieces into a new
throwaway database on the same server, compares row counts with the manifest, drops the database,
and raises an alert (`backup_check_ok` info, `backup_check_failed` warning).

## Restoring after a disaster, from the zips alone

On a fresh PostgreSQL 17 with the `vector` and `pg_trgm` extensions available (the project's
`pgvector/pgvector:pg17` image), with `pg_restore`, `psql`, `unzip` and `jq`:

```bash
export PGHOST=localhost PGUSER=postgres PGPASSWORD=...
jq -r '.volumes[] | "\(.sha256)  \(.file)"' manifest.json | sha256sum -c -
mkdir restore
for z in homedeck-db-*.zip; do mkdir "restore/${z%.zip}"; unzip -q "$z" -d "restore/${z%.zip}"; done
createdb homedeck
R="pg_restore -d homedeck --no-owner --no-privileges --exit-on-error"
$R restore/*/schema/pre-data.dump
for f in restore/*/data/*.dump restore/*/schema/sequences.dump; do [ -f "$f" ] && $R "$f"; done
for v in restore/*/; do
  jq -r '.pieces[] | select(.kind=="copy") | [.name,.load] | @tsv' "$v/volume.json" |
  while IFS=$'\t' read -r name load; do psql -d homedeck -v ON_ERROR_STOP=1 -c "$load" < "$v/$name"; done
done
$R restore/*/schema/post-data.dump
```

Order matters: pre-data first, post-data last. Then start the stack. Not in a backup: secrets,
`server.toml`, the Telegram archive folder, roles. If a step fails, run the same command by hand
to read the reason; the check's failure lines name a piece, never data.

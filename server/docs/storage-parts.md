# Storage in parts — HomeDeck Server

How the system goes on writing on another disk when the first one fills up (Q72, item 4), and
how everything written before stays readable. This is the design the code follows.

## In one paragraph

A **storage part** is a folder on some disk with a number: part 1 is the data folder the system
started with, part 2 the folder on the disk plugged in later, and so on. Each part can hold the
archive, the backups and the exports. For each of these three exactly one part is **active**
(written to); the others are **sealed** (read only). The switch takes under a minute, touches
no old file and changes no format: the archive in every part is a complete, ordinary ChatImport
archive that opens on its own.

## What is possible, and what is not

| Fact | Consequence |
|---|---|
| A container sees only the folders mounted when it was created | Adding a disk recreates the containers (seconds). A script on the host does it; the bot cannot |
| The archive is one folder per chat, whose `state.json` lists that folder's files, in a format promised byte for byte | A chat cannot have files in two folders of one archive. A new part is a new archive, not a longer list |
| `state.json` carries `last_id`, `floor_id` and the state of the history download | A new archive can start exactly where the old one stopped: the collector continues from `last_id` |
| Links on disk are never followed (invariant I7) | The parts cannot be joined with symbolic links |
| Postgres needs a file system with Unix ownership; a Windows disk (NTFS, exFAT) mounted into a container has none | A tablespace on the new disk works on a Linux host, not on Windows. See "The database" |
| Docker does not start a container when the whole disk of a mounted folder is gone; when only the folder is gone, it makes an empty one and starts | Unplugging a disk needs `detach` first, or the script's `refresh` afterwards. A part is known by its `part.json`, never by its folder alone |

## On disk

```text
C:\homedeck\data\                    part 1: mounted as before (/data/archive, /data/backups, …)
E:\homedeck-part-2\                  part 2: mounted at /data/parts/2
├── part.json                        what this folder is, readable without the system
├── archive\                         a complete archive, continuing part 1
├── backups\
└── exports\
```

`part.json`, written when the part is opened and again when it is sealed: the part's number, the
installation's id (so that a disk from another installation is refused), when it was opened and
sealed, and per chat id the first and last message id and dates it holds. No titles and no names.

`config/storage.toml` is the registry, the single source of truth for every service. It is
written atomically, only by the switch below and by the host script (`host_path`, `attached`):

```toml
installation = "01JFX9…"

[active]
archive = 2
backups = 2
exports = 1

[[part]]
number = 1
host_path = "C:/homedeck/data"
opened_at = "2026-12-21T06:11:07Z"
attached = true

[[part]]
number = 2
host_path = "E:/homedeck-part-2"
opened_at = "2027-03-02T14:20:41Z"
attached = true
```

A missing file means one part, number 1, active for everything: today's behaviour, unchanged.

A service finds a part's folder by its number: part 1 is the paths of `DataPaths`, part *n* is
`/data/parts/<n>/{archive,backups,exports}`. A part is **online** when it is marked attached and
its `part.json` (for part 1, its folder) is there.

## Names that leave the disk

Two references to files are stored in Postgres and sent in events. Both get the part's number,
and part 1 keeps today's form, so nothing already stored changes:

| What | Part 1 | Part *n* ≥ 2 |
|---|---|---|
| `messages.archive_part`, `archive_progress.part` | `2026-12_001`, `2026-12_001.jsonl` | `p2:2026-12_001`, `p2:2026-12_001.jsonl` |
| `message_media.file_path`, `MediaJob.file_path` | `chat_-100…/media/…` | `p2/chat_-100…/media/…` |

A chat's folder always ends in `_<chat id>`, so `p2` can never be a chat's folder. One function
per language builds and parses these (`server_common::storage`, `homedeck_common.storage`), and
every reader of a media file goes through it: it checks the number, that the part is online, and
then the path by the same rules as today (plain names, no links). A file of a part that is not
online gives the typed answer "part *n* is not attached", which leaves the job **waiting**
(status `deferred`, reason `part_offline`), never failed: it is done when the disk is back.

## The switch

`deploy/storage.ps1 add -Path E:\homedeck-part-2` on the host:

1. Checks: the folder is new or empty; it is on another disk than the active part (a warning
   otherwise); enough space is free; Docker can mount it.
2. Creates the folders, adds the part to `storage.toml` (attached, not active yet), writes
   `compose.storage.yaml` with the mounts of every attached part, adds that file to
   `COMPOSE_FILE` in `.env`, and runs `docker compose up -d`.
3. Runs `hdctl storage switch 2 [--only archive,backups,exports]` in the control API's
   container and shows its result.

`hdctl storage switch` (and the bot's button, once a part is attached) asks the control API,
which confirms with a token like a cleanup, audits, and then:

1. Backups and exports: from the next write on, they go to the active part. Lists, checks,
   pruning and the monthly restore drill read every online part. Nothing is moved.
2. The archive: a command to the collector, `storage_switch { number }`. With its facade stopped
   (`Host::while_stopped`) the collector, for every chat folder of the active archive:
   - reads `state.json`;
   - copies, byte for byte, the files of the months the daily recheck looks at (`recheck.days`
     back from now), so late edits and deletions of recent messages still find them;
   - writes the state into the new folder unchanged, except that `chunks` lists only the copied
     files. `last_id`, `floor_id` and the history download stay, so a download of old messages
     that was under way continues in the new part;
   - writes both `part.json` files, then `storage.toml` with the new active number, last.

   It then starts again on the new part and catches up from `last_id`.

A crash before the last write leaves the old part active: running the switch again rewrites the
new folder, which it may do only while the new archive holds nothing but what a switch copied
(`part.json` says so). A crash after it is a finished switch.

As built (`services/collector/src/switch.rs`): the new part's `part.json` goes `empty` (the host
script made it) → `copying` → `copied` → [registry written] → `live`. Only the first three may be
rewritten; `live` never. The old part's `part.json` gets its `sealed_at` and its chat spans before
the registry is written. At every start the collector puts the active part right
(`ensure_active_meta`): a `copied` part that the registry already names becomes `live`, and a
`sealed_at` left by a switch that never finished is withdrawn. A request that can be refused
without stopping anything (unknown or detached part, a part of another installation, a part that
holds messages of its own, the active part itself) is refused before the facade is stopped.
Only the month files of the window are copied; the media of those months stay in the old part and
the rows that point at them keep the old part's form (`chat_-100…/media/…`).

`part.json` of part 1 cannot sit in the part's own folder: only `/data/archive`, `/data/config` and
the other sub-folders are mounted into the containers, never `/data`. It is `part-1.json` beside
`storage.toml` (`Storage::meta_path`); without the file part 1 is `live`.

Copied months exist in both parts. That is the overlap by design: the message id says they are
the same, and the newer part is the one that is right.

## Reading several parts

- **The indexer** reads the active archive as it does today, with keys of that part. A sealed
  part is read until its progress equals its `state.json`, then only by `hdctl reindex`, which
  goes through the parts from the oldest, so the newest version of a message wins. "A file has
  vanished, so its messages were trimmed" is concluded **only within the active part, and only
  when that part is online**: an unplugged disk must never empty the search. Reconcile leaves
  sealed parts alone, because the overlap moved some of their rows.
- **The transcriber and vision** resolve media through the shared function.
- **The backups of the database** hold the registry's table too, so a restored system knows its
  parts.
- **Cleanup** of the archive, the backups or the exports covers every online part, names in its
  plan the parts that are not attached, and says that these stay.

As built (`services/indexer/src/parts.rs`, `engine.rs`, `engine/sync.rs`): every pass reads the
registry first — one that cannot be read ends the pass with an error, and nothing is read or
dropped. The readable parts are the online ones whose `part.json` says `live` and whose disk is
this installation's; the active part is read last. A sealed part's chats are read only while a
progress row is missing or differs from the size `state.json` lists, and once a whole sealed part
is complete it is not looked at again until a sweep (every `INDEXER_SWEEP_SECONDS`) or a reindex
forgets that. Progress rows, `messages.archive_part` and media paths carry the part's number; the
rows of one part are never taken for another's (a file missing from part 2 says nothing about
part 1). The state hash of a chat in part 2 or later starts with `p<n>:`, so a switch makes every
chat be looked at once. A sealed part never renames a chat. Reconcile checks the active part
only. `hdctl reindex --from` ignores the `p<n>:` in front of a part when it compares months.

For media (`transcriber`, `vision`): a job whose file is in a part that is not online is saved as
`deferred` with `error = 'part_offline'` and acknowledged; nothing is failed and nothing leaves
the queue. Each service takes its own waiting rows up again every minute, as soon as the part is
online (the transcriber the voice, video-note and audio rows, vision the pictures and documents);
the night queue never picks them. A registry that cannot be read is a retry, not a failure.

The table `storage_parts` (written by the control API at the switch and once a day) mirrors the
registry with what each part holds: chats, messages, bytes, the first and last date, when it was
last seen. `hdctl storage list` and the bot's screen show it; the morning report names a part
that has gone offline.

## Putting the whole together again

Every part is an archive of its own: homedeck's desktop opens each. For one archive out of all
of them, `hdctl storage join --to <folder>` writes a new one: for every chat, month by month, the
records of all parts in part order, the later record of the same message winning, media files
copied, `state.json` rebuilt by `homedeck-chats`. It never changes the parts.

## Unplugging

Any part but the first can be unplugged: the settings and the registry are in the data folder of
part 1, so nothing runs without its disk. `deploy/storage.ps1 detach 2` refuses an active part, marks the part not attached, rewrites
`compose.storage.yaml` without it and recreates the containers. Search, answers and digests go
on: they live in Postgres. What stops is only what needs the files: media not yet transcribed or
described, a full reindex, old backups. `attach 2 -Path F:\…` brings it back, also under another
drive letter. `refresh` repairs the mounts after a disk was pulled out without `detach` (the
containers do not start while the whole disk is missing; the runbook starts with this command).

## The database

Postgres lives in a Docker volume, inside Docker Desktop's disk image. On Windows it cannot
continue on a second disk by itself:

- a tablespace on an NTFS or exFAT disk is refused by Postgres, which must own its files;
- the disk image is one file, and Docker Desktop moves it **as a whole** to another disk
  (Settings → Resources → Disk image location). That is the way on Windows; the runbook has the
  steps, with a backup before them.

On a Linux host a part may also hold `pg`, a folder on ext4 or xfs, mounted into the Postgres
container: `hdctl storage switch <n> --only database` creates the tablespace `hd_part_<n>`, and
`hd_ensure_month_partition` puts new months there. The command checks that Postgres accepts the
folder and otherwise explains the way above. Existing months stay where they are.

The database is derived from the archive and is in the nightly backups, so losing a disk with
it costs time, not data.

## Limits, stated

- One archive writer at a time, one active part per kind.
- The containers are recreated when a disk is added or removed: collection pauses for about a
  minute and catches up by itself.
- The owner plugs in the disk and runs one command on the host; the bot can only say that it is
  time to, and switch to a part that is already attached.

## As built: the control API, the doors, the host script

- **Ownership by part.** `hd_part_number(archive_part)` and `hd_media_part(file_path)`
  (migration 0009) put a key's part number in one place. An upsert from a lower part never
  overwrites a row owned by a higher one (messages, saved media), so reading order does not
  decide who wins. A trim in the active part drops only the rows that part owns and resets the
  progress of the same chat and months in the other parts, so the messages come back from the
  older part, at once or when its disk is back.
- **The switch.** `POST /v1/storage/switch/prepare` and `/run`: only the bot and `hdctl`, a token
  bound to the actor (the cleanup's `Confirmations`), audited. Backups and exports change only the
  registry; the archive is the collector's `storage_switch`, which re-reads the registry right
  before its write and changes only `active.archive`. After a timed-out archive step the other
  steps are not run and the result says the collector may still finish.
- **`storage_parts`** is kept by the control API at a switch, once a day (counts) and every five
  minutes (which parts are online); a part that was online and is not raises the alert
  `storage_part_offline` and a line in the morning report. Backups and exports are written to the
  active part and read from every online one; the cleanup covers every online part and names
  the parts that are not attached (`offline_parts`); the disk watch, the volumes and `/status`
  look at the active part's disks and every other online part's.
- **Doors.** `hdctl storage list|switch|join`, the bot's `/storage` (and the menu's button),
  `GET /v1/storage`. `join` never changes the parts: for every chat, month by month, the records
  of all parts in part order, the later record of a message winning, media copied, `state.json`
  rebuilt by `homedeck-chats`.
- **Host.** `deploy/storage.ps1 add|detach|attach|refresh` writes the registry, the new part's
  `part.json` (state `empty`) and `compose.storage.yaml` (read-write only for the collector and
  the control API), and recreates the containers.
- **Not built.** The Postgres tablespace on a Linux host (`--only database`); a media file of a
  copied month is not copied (see above).

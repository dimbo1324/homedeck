# The Telegram Archive Format

What the chat archive looks like on disk, byte for byte. The format was created by
ChatImport, the Python program whose place homedeck's Telegram module takes, and it is a
**contract**: homedeck reads everything ChatImport wrote and writes the same bytes, so an
archive can move between the two without a conversion. The code is in
`crates/homedeck-chats`; the golden files that hold it to the contract, recorded from
ChatImport's own code, are in `tests/golden/chatimport/fixtures/`.

The current version is `1`, the `v` field of every record and of `state.json`. A new
optional field does not change it. Removing a field or changing its meaning does (I5).

## Folders and files

```text
<archive root>/
├── _homedeck.lock                  held by the one process that writes
├── _trim_log.jsonl                 one line for every trim
├── _unrouted_deletes.jsonl         deletions that arrived without a chat id
├── _exports/<chat folder>.json     results of the JSON export
├── _packs/<pack id>/               knowledge packs
└── <slug>_<chat id>/               one chat
    ├── state.json
    ├── 2026-10_001.jsonl           a part: one month, up to a size limit
    ├── 2026-11_001.jsonl
    ├── 2026-11_002.jsonl
    ├── .2026-11.commit.json        journal of a month being rewritten
    ├── .2026-11_001.jsonl.new      a prepared part, during a rewrite only
    ├── .<name>.<random>.tmp        temporary file of an atomic write
    └── media/2026-11/12345.jpg     saved media, when the owner turned it on
```

- A name that begins with `_` belongs to the service files and is never a chat.
- Folders and parts are always visited in name order, so every result is deterministic.
- A link is never followed: a link named like a chat folder or a part is ignored (I7).
- The folder of a chat is found by the `chat_id` inside `state.json`. Only when no state
  names it does the suffix `_<chat id>` of a folder without a readable state count. Renaming
  a chat therefore never loses its folder.

### The folder name

`slug` is the chat's name in Latin letters: NFC, a transliteration table for Cyrillic and a
few European letters, NFKD with everything outside ASCII removed, lower case, every run of
other characters than `a-z 0-9 _ -` replaced by one `_`, cut to 40 characters, `_` and `-`
trimmed from both ends. An empty result becomes `chat`.

### Part names

`YYYY-MM_NNN.jsonl`: the month `01` to `12`, the number `001` to `999`. `000` and month `13`
are not part names. A month that needs a thousandth part is an error, never an overflow. The
**part key**, used in `state.json`, is the name without `.jsonl`.

The month of a record is taken in UTC from `date` for a message, `edit_date` for an edit and
`fetched_at` for a deletion or a saved medium.

## Records

One record is one line. Keys always come in the order below, and a missing value is written
as `null`, not left out.

### `message`

| Key | Type | Meaning |
|---|---|---|
| `v` | integer | `1` |
| `kind` | string | `"message"` |
| `source` | string | `"telegram"`; only messages carry it |
| `chat_id` | integer | Marked chat id |
| `msg_id` | integer | Message id inside the chat |
| `date` | string | When it was sent |
| `edit_date` | string or null | Last edit |
| `fetched_at` | string | When it was received |
| `sender_id` | integer or null | Marked sender id |
| `sender_name` | string or null | `null` when names are turned off |
| `sender_username` | string or null | Without the `@`; `null` when names are turned off |
| `text` | string | Empty when the message has none |
| `reply_to_msg_id` | integer or null | The message this one answers |
| `topic_id` | integer or null | Forum topic |
| `grouped_id` | integer or null | Album |
| `forwarded` | boolean | |
| `service` | string or null | `join`, `leave`, `pin`, `title_change`, `photo_change`, `delete_photo`, `created`, `migrate`, `topic_create`, `topic_edit`, `call` or `other` |
| `link` | string or null | Address of the message on `t.me` |
| `media` | object or null | See below |
| `raw` | object | Optional. ChatImport could write it; homedeck never does, but keeps it |

`media` holds `type` (`photo`, `sticker`, `voice`, `video_note`, `video`, `audio`,
`document`), `mime`, `size`, `duration`, `width`, `height`, `file_name` and `file`, in this
order.

### The other kinds

| Kind | Keys in order |
|---|---|
| `edit` | `v`, `kind`, `chat_id`, `msg_id`, `edit_date`, `text`, `media`, `detected_by`, `fetched_at` |
| `delete` | `v`, `kind`, `chat_id`, `msg_ids`, `detected_by`, `fetched_at` |
| `media_saved` | `v`, `kind`, `chat_id`, `msg_id`, `file`, `fetched_at` |

`detected_by` is `event` for something Telegram announced and `recheck` for something found
later by comparing the archive with the chat. `file` is relative to the chat folder.

### Example, invented

```json
{"v":1,"kind":"message","source":"telegram","chat_id":-1001234567890,"msg_id":4821,"date":"2026-11-30T15:04:05Z","edit_date":null,"fetched_at":"2026-11-30T15:04:09Z","sender_id":555000111,"sender_name":null,"sender_username":null,"text":"Does any bank open an account without residency?","reply_to_msg_id":4810,"topic_id":null,"grouped_id":null,"forwarded":false,"service":null,"link":"https://t.me/c/1234567890/4821","media":null}
{"v":1,"kind":"delete","chat_id":-1001234567890,"msg_ids":[4822,4823],"detected_by":"recheck","fetched_at":"2026-12-01T04:00:12Z"}
```

### Identifiers and links

A marked id is `id` for a user, `-id` for a basic group, and `-(1 000 000 000 000 + id)` for a
channel or a supergroup. A message's address is `https://t.me/<username>/<msg_id>` when the
chat is public, `https://t.me/c/<channel id>/<msg_id>` for a private supergroup, and there is
none for a basic group.

## The bytes of a line

1. UTF-8 without a BOM, `\n` at the end on every system, no spaces around `,` and `:`.
2. Characters outside ASCII are written as they are, except `U+2028`, `U+2029` and `U+0085`,
   which are escaped, because some readers take them for the end of a line.
3. Control characters are escaped as `\b \f \n \r \t` or as `\u00xx` with lower-case digits.
   `/` and `U+007F` are not escaped.
4. Dates are UTC with whole seconds and a `Z`. On reading, another offset and fractions of a
   second are accepted too.

**A line that was read is never written from its parsed form.** When a month is rewritten,
the original bytes of every existing line are carried over, so `raw`, unknown kinds, unknown
fields and lines that cannot be parsed at all survive. Only white space around a line
(`\r`, padding, blank lines) is dropped, as ChatImport does.

## The order of lines

- The sort key of a record is its `msg_id`, and the largest of `msg_ids` for a deletion.
- A live batch is appended sorted by month and key; records with the same key keep the order
  they arrived in.
- When older messages are merged into a month, a message comes before other records with the
  same key, and a line that cannot be parsed stays right after the line it followed. A
  message whose id is already in the month is skipped.

## `state.json`

```json
{
  "v": 1,
  "chat_id": -1001234567890,
  "title": "Example group",
  "username": "example_group",
  "phase": "live",
  "last_id": 4823,
  "floor_id": 0,
  "floor_reason": null,
  "last_recheck_at": "2026-12-01T04:00:12Z",
  "newest_date": "2026-11-30T15:04:05Z",
  "backfill": {
    "done": false,
    "head_id": 4823,
    "oldest_done_id": 3100,
    "started_at": "2026-11-29T10:00:00Z"
  },
  "chunks": {
    "2026-10_001": {
      "records": 1200,
      "first_id": 3100,
      "last_id": 4300,
      "bytes": 812345
    }
  },
  "updated_at": "2026-12-01T04:00:13Z"
}
```

- Indented by two spaces, `chunks` sorted by key, `\n` at the end, replaced atomically.
- `phase` is `recover`, `head_backfill`, `catch_up`, `live`, `paused` or `no_access`.
- `floor_id` is the lowest id the collector may fetch. It rises after a trim, so deleted
  history is not downloaded again; `floor_reason` says what raised it.
- `chunks` counts every record of a part; `first_id` and `last_id` count messages only.
- A key of `chunks` that is not a part name is dropped on reading. Otherwise a key such as
  `../x` could make a trim delete a file outside the chat folder.

Reading has three outcomes that must not be mixed up: the file is missing or damaged, and the
state is **rebuilt** from the parts; the file exists but cannot be read right now, and
**nothing is changed**; the file is good.

## Rewriting a month

Each part is replaced atomically, but a month of several parts is not one file. So a rewrite
goes through a journal:

1. the new parts are written as `.YYYY-MM_NNN.jsonl.new`;
2. the journal `.YYYY-MM.commit.json` is written: `{"month": "2026-11", "parts": 3}`;
3. the prepared parts are renamed into place;
4. parts with higher numbers than the new last one are deleted;
5. the journal is deleted.

A month that is one part before and after is replaced directly. After a crash, a journal
means that the rewrite is **finished**; prepared parts without a journal are **deleted**.

## Recovery

On every start, before anything is written, a chat folder is recovered: stale temporary
files are deleted, journals are finished, and the end of every part whose size differs from
`state.json` is checked. A cut or damaged last line is removed, and a whole last line without
its `\n` gets one. A part is never rewritten for this. A part of the recorded size is accepted
without being opened. When parts were deleted by hand, `floor_id` rises with
`floor_reason` `"manual_delete"`, and the deleted history is not fetched again.

## The service files

- `_homedeck.lock`: one writer for the whole archive. The lock is the operating system's, so
  it disappears with the process. ChatImport uses a lock of its own; the two programs must not
  write to one archive at the same time.
- `_trim_log.jsonl`: `when`, `kind`, `chat_id`, `pct`, `parts`, `records`, `bytes`, `reason`.
  Unlike the parts, these lines have a space after `,` and `:`.
- `_unrouted_deletes.jsonl`: `delete` records with `"chat_id": null`. Above 2 MiB only the
  last whole lines that fit into 1 MiB are kept.
- `_exports/<chat folder>.json`: one JSON array of a chat's messages. Names and `raw` are left
  out unless the owner asks for them. A part that cannot be read stops the export and leaves
  the previous file as it was.

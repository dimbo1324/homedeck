-- Storage in parts (docs/storage-parts.md).
--
-- Two functions that put the part number of a stored key in one place, and the table the
-- control API keeps beside the registry (`config/storage.toml`, the single source of truth).

-- The part a key belongs to: `messages.archive_part` and `archive_progress.part` are
-- `2026-12_001` for part 1 and `p2:2026-12_001` for part 2 and later. NULL (a cleaned row) is
-- 0, which every part overwrites.
CREATE FUNCTION hd_part_number(key text) RETURNS integer
LANGUAGE sql IMMUTABLE PARALLEL SAFE AS $$
    SELECT CASE
        WHEN key IS NULL THEN 0
        WHEN key ~ '^p[0-9]+:' THEN substring(key FROM 2 FOR position(':' IN key) - 2)::integer
        ELSE 1
    END
$$;

-- The same for `message_media.file_path`: `chat_-100.../media/...` is part 1,
-- `p2/chat_-100.../media/...` part 2. NULL is 0.
CREATE FUNCTION hd_media_part(path text) RETURNS integer
LANGUAGE sql IMMUTABLE PARALLEL SAFE AS $$
    SELECT CASE
        WHEN path IS NULL THEN 0
        WHEN path ~ '^p[0-9]+/' THEN substring(path FROM 2 FOR position('/' IN path) - 2)::integer
        ELSE 1
    END
$$;

-- What the registry says about each part and what each holds. Written by the control API at a
-- switch and once a day; `online` is what it saw then. The registry wins on any disagreement.
CREATE TABLE storage_parts (
    number         integer PRIMARY KEY CHECK (number BETWEEN 1 AND 99),
    host_path      text NOT NULL DEFAULT '',
    attached       boolean NOT NULL,
    online         boolean NOT NULL,
    active_for     text[] NOT NULL DEFAULT '{}',
    opened_at      timestamptz,
    chats          integer NOT NULL DEFAULT 0,
    messages       bigint NOT NULL DEFAULT 0,
    bytes          bigint NOT NULL DEFAULT 0,
    first_at       timestamptz,
    last_at        timestamptz,
    last_seen_at   timestamptz,
    offline_since  timestamptz,
    updated_at     timestamptz NOT NULL DEFAULT now()
);

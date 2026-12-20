-- Sources and messages (spec §5.3). Everything here is derived from the archive and can be
-- rebuilt by `hdctl reindex`, except the owner's own settings: `library_entries`, and the
-- `local_only`, `tags` and `lang_hint` of `chats`.

-- A library entry as the owner added it. `chats.toml` stays ChatImport-compatible and holds
-- the reference itself; the database keeps only a key derived from it and a display form
-- with any invitation hash replaced by `+…`, so a database dump never carries the hash.
CREATE TABLE library_entries (
    ref_key      text PRIMARY KEY,          -- sha256 of the normalised reference
    ref_display  text NOT NULL,
    name         text,
    chat_id      bigint,
    local_only   boolean NOT NULL DEFAULT false,
    tags         text[] NOT NULL DEFAULT '{}',
    lang_hint    text,
    resolution   text,                      -- the collector's last lookup status
    added_at     timestamptz NOT NULL DEFAULT now(),
    added_by     text NOT NULL,
    updated_at   timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX library_entries_chat ON library_entries (chat_id) WHERE chat_id IS NOT NULL;

CREATE TABLE chats (
    chat_id        bigint PRIMARY KEY,
    title          text,
    username       text,
    kind           text,                    -- channel | supergroup | group
    folder         text,                    -- the archive folder, `<slug>_<chat_id>`
    enabled        boolean NOT NULL DEFAULT true,
    local_only     boolean NOT NULL DEFAULT false,   -- only a local model may read it
    lang_hint      text,
    tags           text[] NOT NULL DEFAULT '{}',
    added_at       timestamptz NOT NULL DEFAULT now(),
    settings       jsonb NOT NULL DEFAULT '{}',
    message_count  bigint NOT NULL DEFAULT 0,
    first_at       timestamptz,
    last_at        timestamptz,
    updated_at     timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX chats_tags ON chats USING gin (tags);
CREATE INDEX chats_local_only ON chats (chat_id) WHERE local_only;

-- Messages, partitioned by month on `date` (UTC). The default partition is a safety net;
-- `hd_ensure_month_partition` is called before a month is written and moves any rows the
-- default caught into the month's own partition.
CREATE TABLE messages (
    chat_id          bigint NOT NULL,
    msg_id           bigint NOT NULL,
    date             timestamptz NOT NULL,
    edit_date        timestamptz,
    deleted_at       timestamptz,
    sender_id        bigint,
    text             text,
    aux_text         text,                  -- media transcripts, OCR, descriptions, link texts
    reply_to         bigint,
    topic_id         bigint,
    grouped_id       bigint,
    thread_id        bigint,
    forwarded        boolean NOT NULL DEFAULT false,
    service          text,
    link             text,
    media            jsonb,
    views            integer,
    forwards         integer,
    reactions        jsonb,                 -- {"total": N, "top": [["👍", 12], ...]}
    reactions_total  integer,
    urls             text[],
    lang             text,
    text_hash        bigint,
    simhash          bigint,
    tsv              tsvector,
    archive_part     text,
    ingested_at      timestamptz NOT NULL DEFAULT now(),
    updated_at       timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (chat_id, msg_id, date)
) PARTITION BY RANGE (date);

CREATE TABLE messages_default PARTITION OF messages DEFAULT;

CREATE INDEX messages_tsv ON messages USING gin (tsv);
CREATE INDEX messages_trgm ON messages USING gin (text gin_trgm_ops);
CREATE INDEX messages_chat_date ON messages (chat_id, date);
CREATE INDEX messages_chat_msg ON messages (chat_id, msg_id);
CREATE INDEX messages_date ON messages (date);
CREATE INDEX messages_text_hash ON messages (text_hash) WHERE text_hash IS NOT NULL;
CREATE INDEX messages_reply ON messages (chat_id, reply_to) WHERE reply_to IS NOT NULL;
CREATE INDEX messages_thread ON messages (chat_id, thread_id) WHERE thread_id IS NOT NULL;
CREATE INDEX messages_grouped ON messages (chat_id, grouped_id) WHERE grouped_id IS NOT NULL;

CREATE FUNCTION hd_ensure_month_partition(at timestamptz) RETURNS text
LANGUAGE plpgsql AS $$
DECLARE
    month_start timestamptz := date_trunc('month', at AT TIME ZONE 'UTC') AT TIME ZONE 'UTC';
    month_end   timestamptz := month_start + interval '1 month';
    part_name   text := format('messages_%s', to_char(month_start AT TIME ZONE 'UTC', 'YYYY_MM'));
    stray       bigint;
BEGIN
    IF to_regclass(part_name) IS NOT NULL THEN
        RETURN part_name;
    END IF;
    -- Serialise concurrent creators of the same month.
    PERFORM pg_advisory_xact_lock(hashtext(part_name));
    IF to_regclass(part_name) IS NOT NULL THEN
        RETURN part_name;
    END IF;

    SELECT count(*) INTO stray FROM messages_default
        WHERE date >= month_start AND date < month_end;
    IF stray > 0 THEN
        EXECUTE format('CREATE TEMP TABLE hd_stray ON COMMIT DROP AS
            WITH moved AS (DELETE FROM messages_default WHERE date >= %L AND date < %L RETURNING *)
            SELECT * FROM moved', month_start, month_end);
    END IF;

    EXECUTE format('CREATE TABLE %I PARTITION OF messages FOR VALUES FROM (%L) TO (%L)',
                   part_name, month_start, month_end);

    IF stray > 0 THEN
        EXECUTE 'INSERT INTO messages SELECT * FROM hd_stray';
    END IF;
    RETURN part_name;
END
$$;

-- One file per message. `status`: pending | done | failed | skipped.
CREATE TABLE message_media (
    chat_id       bigint NOT NULL,
    msg_id        bigint NOT NULL,
    date          timestamptz NOT NULL,
    type          text NOT NULL,            -- voice | video_note | audio | photo | document | video | sticker | other
    mime          text,
    file_path     text,                     -- relative to the archive root
    sha256        text,
    size          bigint,
    duration      double precision,
    status        text NOT NULL DEFAULT 'pending',
    text          text,                     -- transcript or OCR
    description   text,                     -- a picture's description from the VLM
    model         text,
    processed_at  timestamptz,
    error         text,
    attempts      integer NOT NULL DEFAULT 0,
    updated_at    timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (chat_id, msg_id)
);
CREATE INDEX message_media_sha ON message_media (sha256) WHERE sha256 IS NOT NULL;
CREATE INDEX message_media_status ON message_media (type, status);

-- One result per file content: a file seen twice is processed once (F-TR-5, F-VI-6).
CREATE TABLE media_blobs (
    sha256        text PRIMARY KEY,
    kind          text NOT NULL,            -- transcript | ocr | vision | document
    text          text,
    description   text,
    lang          text,
    pages         integer,
    model         text,
    processed_at  timestamptz NOT NULL DEFAULT now()
);

-- Pages behind links. Written by the indexer from `enrich.done.link` (the linker has no
-- database). `status`: ok | skipped | blocked | too_large | unsupported | http_<code> | error.
CREATE TABLE links (
    url_hash       text PRIMARY KEY,
    url            text NOT NULL,
    final_url      text,
    domain         text NOT NULL,
    status         text NOT NULL,
    content_type   text,
    title          text,
    text           text,
    lang           text,
    summary        text,                    -- generated lazily (F-LN-6)
    summary_model  text,
    extractor      text,
    fetched_at     timestamptz,
    expires_at     timestamptz,             -- 30 days after fetching; may be fetched again
    error          text
);
CREATE INDEX links_domain ON links (domain);

CREATE TABLE message_links (
    chat_id          bigint NOT NULL,
    msg_id           bigint NOT NULL,
    url_hash         text NOT NULL,
    date             timestamptz NOT NULL,
    internal_chat_id bigint,                -- a t.me link to a message of the archive
    internal_msg_id  bigint,
    PRIMARY KEY (chat_id, msg_id, url_hash)
);
CREATE INDEX message_links_url ON message_links (url_hash);

-- 1024-dimensional vectors as halfvec (2 bytes per number), cosine HNSW (spec §3.2, §5.3).
CREATE TABLE embeddings (
    chat_id      bigint NOT NULL,
    msg_id       bigint NOT NULL,
    kind         text NOT NULL,             -- text | media | link
    date         timestamptz NOT NULL,
    model        text NOT NULL,
    text_sha256  text NOT NULL,
    vec          halfvec(1024) NOT NULL,
    created_at   timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (chat_id, msg_id, kind)
);
CREATE INDEX embeddings_hnsw ON embeddings USING hnsw (vec halfvec_cosine_ops);
CREATE INDEX embeddings_date ON embeddings (date);

-- How far the indexer read each part of the archive: bytes and records, plus checksums of
-- both ends so that a rewritten part (backfill, trim) is noticed and re-read (F-IDX-3).
CREATE TABLE archive_progress (
    chat_id          bigint NOT NULL,
    part             text NOT NULL,         -- `2026-12_001.jsonl`
    bytes_indexed    bigint NOT NULL DEFAULT 0,
    records_indexed  bigint NOT NULL DEFAULT 0,
    head_crc         bigint,
    tail_crc         bigint,
    updated_at       timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (chat_id, part)
);

-- What `state.json` last said per chat, to notice a change without reading the parts.
CREATE TABLE archive_state (
    chat_id     bigint PRIMARY KEY,
    folder      text NOT NULL,
    state_hash  text NOT NULL,
    chunks      jsonb NOT NULL DEFAULT '{}',
    seen_at     timestamptz NOT NULL DEFAULT now()
);

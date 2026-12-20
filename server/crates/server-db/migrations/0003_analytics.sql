-- Analytics (spec §6.8): discussions, duplicates, topics, relevance, sketches, hot items.

CREATE TABLE threads (
    thread_id    bigint NOT NULL,
    chat_id      bigint NOT NULL,
    root_msg_id  bigint NOT NULL,
    msg_count    integer NOT NULL,
    authors      integer NOT NULL,
    replies      integer NOT NULL DEFAULT 0,
    first_at     timestamptz NOT NULL,
    last_at      timestamptz NOT NULL,
    updated_at   timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (chat_id, thread_id)
);
CREATE INDEX threads_last ON threads (last_at);

CREATE TABLE thread_members (
    chat_id    bigint NOT NULL,
    thread_id  bigint NOT NULL,
    msg_id     bigint NOT NULL,
    PRIMARY KEY (chat_id, msg_id)
);
CREATE INDEX thread_members_thread ON thread_members (chat_id, thread_id);

-- Exact copies (by `text_hash`) and near copies (SimHash, Hamming distance ≤ 3).
CREATE TABLE dup_clusters (
    cluster_id     bigserial PRIMARY KEY,
    text_hash      bigint,
    simhash        bigint,
    first_chat_id  bigint NOT NULL,
    first_msg_id   bigint NOT NULL,
    first_at       timestamptz NOT NULL,
    last_at        timestamptz NOT NULL,
    copies         integer NOT NULL DEFAULT 1,
    chats          integer NOT NULL DEFAULT 1,
    chat_ids       bigint[] NOT NULL DEFAULT '{}'
);
CREATE UNIQUE INDEX dup_clusters_hash ON dup_clusters (text_hash) WHERE text_hash IS NOT NULL;

CREATE TABLE dup_members (
    chat_id     bigint NOT NULL,
    msg_id      bigint NOT NULL,
    cluster_id  bigint NOT NULL REFERENCES dup_clusters (cluster_id) ON DELETE CASCADE,
    exact       boolean NOT NULL,
    PRIMARY KEY (chat_id, msg_id)
);
CREATE INDEX dup_members_cluster ON dup_members (cluster_id);

-- Four 16-bit bands of each SimHash: two hashes within distance 3 share at least one band
-- exactly (pigeonhole), so candidates come from an equality lookup.
CREATE TABLE simhash_bands (
    band     smallint NOT NULL,             -- 0..3
    value    integer NOT NULL,              -- the band's 16 bits
    chat_id  bigint NOT NULL,
    msg_id   bigint NOT NULL,
    simhash  bigint NOT NULL,
    date     timestamptz NOT NULL,
    PRIMARY KEY (band, value, chat_id, msg_id)
);
CREATE INDEX simhash_bands_date ON simhash_bands (date);

CREATE TABLE topics (
    topic_id     bigserial PRIMARY KEY,
    period_from  timestamptz NOT NULL,
    period_to    timestamptz NOT NULL,
    label        text NOT NULL,
    keywords     text[] NOT NULL DEFAULT '{}',
    size         integer NOT NULL,
    centroid     halfvec(1024),
    model        text,
    created_at   timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX topics_period ON topics (period_from, period_to);

CREATE TABLE message_topics (
    chat_id   bigint NOT NULL,
    msg_id    bigint NOT NULL,
    topic_id  bigint NOT NULL REFERENCES topics (topic_id) ON DELETE CASCADE,
    score     real NOT NULL,
    PRIMARY KEY (chat_id, msg_id, topic_id)
);
CREATE INDEX message_topics_topic ON message_topics (topic_id);

-- `decided_by`: embed | llm | feedback.
CREATE TABLE relevance (
    chat_id        bigint NOT NULL,
    msg_id         bigint NOT NULL,
    profile_topic  text NOT NULL,
    score          real NOT NULL,
    model          text,
    decided_by     text NOT NULL,
    summary        text,                    -- level 4: the gist the model extracted
    decided_at     timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (chat_id, msg_id, profile_topic)
);
CREATE INDEX relevance_topic_score ON relevance (profile_topic, score DESC);

-- The interests profile's examples with their vectors: from `interests.toml` and from the
-- bot's feedback buttons.
CREATE TABLE interest_examples (
    id         bigserial PRIMARY KEY,
    topic      text NOT NULL,
    polarity   text NOT NULL,               -- positive | negative
    text       text NOT NULL,
    source     text NOT NULL,               -- config | feedback
    vec        halfvec(1024),
    model      text,
    created_at timestamptz NOT NULL DEFAULT now(),
    UNIQUE (topic, polarity, text)
);

-- Fixed-memory counters per (chat, day): Count-Min Sketch, Space-Saving top-K, HyperLogLog.
CREATE TABLE sketches (
    day      date NOT NULL,
    chat_id  bigint NOT NULL,
    kind     text NOT NULL,                 -- cms | topk | hll_authors
    data     bytea NOT NULL,
    PRIMARY KEY (day, chat_id, kind)
);

-- Only the top-K terms of a day, never the whole vocabulary (stage 5 acceptance).
CREATE TABLE term_daily (
    day      date NOT NULL,
    chat_id  bigint NOT NULL,
    term     text NOT NULL,
    count    integer NOT NULL,
    PRIMARY KEY (day, chat_id, term)
);
CREATE INDEX term_daily_term ON term_daily (term, day);

-- Roll-ups day → week → month (`period` is the ISO week's Monday or the month's first day).
CREATE TABLE term_rollups (
    grain     text NOT NULL,                -- week | month
    period    date NOT NULL,
    chat_id   bigint NOT NULL,
    term      text NOT NULL,
    count     integer NOT NULL,
    PRIMARY KEY (grain, period, chat_id, term)
);

CREATE TABLE chat_daily (
    day       date NOT NULL,
    chat_id   bigint NOT NULL,
    messages  integer NOT NULL,
    authors   integer NOT NULL,
    replies   integer NOT NULL,
    views     bigint NOT NULL DEFAULT 0,
    forwards  bigint NOT NULL DEFAULT 0,
    reactions bigint NOT NULL DEFAULT 0,
    PRIMARY KEY (day, chat_id)
);

-- `item_type`: thread | topic | dup_cluster.
CREATE TABLE hot_items (
    period_from  timestamptz NOT NULL,
    period_to    timestamptz NOT NULL,
    item_type    text NOT NULL,
    item_id      text NOT NULL,
    score        double precision NOT NULL,
    features     jsonb NOT NULL,
    computed_at  timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (period_from, period_to, item_type, item_id)
);
CREATE INDEX hot_items_score ON hot_items (period_from, period_to, score DESC);

-- Digests, schedules, heartbeats, audit, failures, caches, settings, the agent's
-- conversations, the quality set and, for stage 6, facts.

-- `status`: building | draft | approved | published | rejected | failed.
CREATE TABLE digests (
    id             bigserial PRIMARY KEY,
    period_from    timestamptz NOT NULL,
    period_to      timestamptz NOT NULL,
    target_chat    text NOT NULL,
    status         text NOT NULL,
    content_md     text,
    items          jsonb NOT NULL DEFAULT '[]',
    model          text,
    schedule       text,
    requested_by   text NOT NULL,
    created_at     timestamptz NOT NULL DEFAULT now(),
    decided_at     timestamptz,
    decided_by     text,
    publish_at     timestamptz,             -- auto mode: published then unless rejected
    published_ids  bigint[] NOT NULL DEFAULT '{}',
    telegraph_url  text,
    error          text
);
CREATE INDEX digests_status ON digests (status, created_at DESC);
CREATE INDEX digests_publish_at ON digests (publish_at) WHERE status = 'approved';

CREATE TABLE digest_feedback (
    digest_id  bigint NOT NULL REFERENCES digests (id) ON DELETE CASCADE,
    item_no    integer NOT NULL,
    verdict    text NOT NULL,               -- up | down
    at         timestamptz NOT NULL DEFAULT now(),
    actor      text NOT NULL,
    PRIMARY KEY (digest_id, item_no, actor)
);

-- `misfire`: run_once | skip | run_all.
CREATE TABLE schedules (
    name         text PRIMARY KEY,
    cron         text NOT NULL,
    tz           text NOT NULL,
    enabled      boolean NOT NULL DEFAULT true,
    misfire      text NOT NULL,
    max_catchup  interval,                  -- run_once only when missed by less than this
    payload      jsonb NOT NULL DEFAULT '{}',
    last_run_at  timestamptz,
    next_run_at  timestamptz,
    last_result  text
);

CREATE TABLE heartbeat (
    service  text PRIMARY KEY,
    at       timestamptz NOT NULL,
    version  text
);

-- Every sleep or power-off the control API noticed, with what it did about it.
CREATE TABLE wake_events (
    id               bigserial PRIMARY KEY,
    at               timestamptz NOT NULL DEFAULT now(),
    down_since       timestamptz NOT NULL,
    downtime_s       bigint NOT NULL,
    summary          jsonb NOT NULL
);

-- `actor`: tg:<id> | cli | mcp | system. Parameters never hold a code, a password or a token.
CREATE TABLE audit_log (
    id       bigserial PRIMARY KEY,
    at       timestamptz NOT NULL DEFAULT now(),
    actor    text NOT NULL,
    channel  text NOT NULL,                 -- bot | cli | mcp | scheduler | api
    action   text NOT NULL,
    params   jsonb NOT NULL DEFAULT '{}',
    result   text NOT NULL
);
CREATE INDEX audit_log_at ON audit_log (at DESC);

CREATE TABLE failed_jobs (
    id        bigserial PRIMARY KEY,
    stream    text NOT NULL,
    subject   text NOT NULL,
    payload   jsonb,
    error     text NOT NULL,
    attempts  integer NOT NULL,
    at        timestamptz NOT NULL DEFAULT now(),
    retried_at timestamptz
);
CREATE INDEX failed_jobs_at ON failed_jobs (at DESC);

-- Consumers that are not naturally idempotent remember which events they handled.
CREATE TABLE event_dedup (
    consumer  text NOT NULL,
    event_id  text NOT NULL,
    at        timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (consumer, event_id)
);
CREATE INDEX event_dedup_at ON event_dedup (at);

-- The semantic cache of questions (spec F-AG-6): reused at cosine ≥ 0.92 for the same
-- scope, until new data arrives in that scope or 24 hours pass.
CREATE TABLE answer_cache (
    id          bigserial PRIMARY KEY,
    question    text NOT NULL,
    q_vec       halfvec(1024) NOT NULL,
    answer      text NOT NULL,
    sources     jsonb NOT NULL,
    scope       jsonb NOT NULL,
    scope_key   text NOT NULL,              -- sha256 of the normalised scope
    model       text NOT NULL,
    created_at  timestamptz NOT NULL DEFAULT now(),
    expires_at  timestamptz NOT NULL,
    hits        integer NOT NULL DEFAULT 0
);
CREATE INDEX answer_cache_scope ON answer_cache (scope_key, expires_at);
CREATE INDEX answer_cache_hnsw ON answer_cache USING hnsw (q_vec halfvec_cosine_ops);

CREATE TABLE settings (
    key         text PRIMARY KEY,
    value       jsonb NOT NULL,
    updated_at  timestamptz NOT NULL DEFAULT now()
);

-- The agent's conversations (the bot's `/ask` and free text).
CREATE TABLE agent_conversations (
    id          text PRIMARY KEY,
    actor       text NOT NULL,
    scope       jsonb NOT NULL DEFAULT '{}',
    created_at  timestamptz NOT NULL DEFAULT now(),
    updated_at  timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE agent_turns (
    conversation_id  text NOT NULL REFERENCES agent_conversations (id) ON DELETE CASCADE,
    n                integer NOT NULL,
    role             text NOT NULL,         -- user | assistant
    content          text NOT NULL,
    citations        jsonb NOT NULL DEFAULT '[]',
    model            text,
    at               timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (conversation_id, n)
);

-- Stage 5: the golden set of questions with known answers, run nightly.
CREATE TABLE golden_questions (
    id                bigserial PRIMARY KEY,
    question          text NOT NULL,
    expected_msg_ids  jsonb NOT NULL DEFAULT '[]',   -- [[chat_id, msg_id], ...]
    expected_keywords text[] NOT NULL DEFAULT '{}',
    enabled           boolean NOT NULL DEFAULT true
);

CREATE TABLE golden_runs (
    id          bigserial PRIMARY KEY,
    at          timestamptz NOT NULL DEFAULT now(),
    questions   integer NOT NULL,
    recall_at_10 real NOT NULL,
    keyword_hit real NOT NULL,
    details     jsonb NOT NULL
);

-- Stage 6: facts with a validity period. Never deleted by the archive's clean-up.
CREATE TABLE facts (
    id           bigserial PRIMARY KEY,
    entity       text NOT NULL,
    statement    text NOT NULL,
    valid_from   timestamptz,
    valid_to     timestamptz,
    replaced_by  bigint REFERENCES facts (id),
    sources      jsonb NOT NULL DEFAULT '[]',
    created_at   timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX facts_entity ON facts (entity);

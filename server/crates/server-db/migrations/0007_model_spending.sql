-- The spending guard (Q73 item 9): what every model reply cost in tokens, kept by the day, so
-- every service counts into one place and the count survives a restart.

-- One row per (day, alias, model), added to atomically by `INSERT .. ON CONFLICT DO UPDATE`.
-- `day` is the day in the zone `[spending] day_zone` names (UTC unless the owner chose
-- otherwise), computed by the writer. `alias` is the alias the caller asked LiteLLM for;
-- `model` is the model that really answered ('' when LiteLLM did not say). A reply without a
-- usage block is counted by an estimate: `estimated_calls` says how many such replies and
-- `estimated_tokens` how many of the tokens came from them.
CREATE TABLE model_spending (
    day               date NOT NULL,
    alias             text NOT NULL,
    model             text NOT NULL DEFAULT '',
    calls             bigint NOT NULL DEFAULT 0,
    tokens_in         bigint NOT NULL DEFAULT 0,
    tokens_out        bigint NOT NULL DEFAULT 0,
    estimated_calls   bigint NOT NULL DEFAULT 0,
    estimated_tokens  bigint NOT NULL DEFAULT 0,
    updated_at        timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (day, alias, model)
);

-- One row per (day, alias): how the model chain behind an alias behaved. `refused` counts calls
-- the guard turned away, `degraded` replies that came after LiteLLM tried fallbacks,
-- `exhausted` calls no model of the chain answered (a 429 or a 5xx from the gateway), `clean`
-- replies from the alias's own first model. The `last_*` instants let the watch tell that the
-- chain recovered after it was exhausted.
CREATE TABLE model_chain_days (
    day                date NOT NULL,
    alias              text NOT NULL,
    refused            bigint NOT NULL DEFAULT 0,
    degraded           bigint NOT NULL DEFAULT 0,
    exhausted          bigint NOT NULL DEFAULT 0,
    clean              bigint NOT NULL DEFAULT 0,
    last_refused_at    timestamptz,
    last_degraded_at   timestamptz,
    last_exhausted_at  timestamptz,
    last_clean_at      timestamptz,
    PRIMARY KEY (day, alias)
);

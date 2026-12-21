-- The system's figures about itself (Q72 item 5, Q73 items 1 and 11): daily sums of every
-- process's `finished` lines, kept reports, and daily samples of sizes and free space.

-- One row per (day, service, process, label, outcome), added to by the nightly log archive in
-- the same transaction that moves its watermark, so a line is counted exactly once. `label` is
-- a few fixed, non-private fields of the line (`tool=search_messages`, `alias=smart-cloud
-- model=...`); `buckets` counts runs per duration bucket (upper bounds in
-- control-api `reports::figures::BUCKET_BOUNDS_MS`, the last bucket is "longer than all").
CREATE TABLE process_figures (
    day         date NOT NULL,                  -- UTC day of the line
    service     text NOT NULL,
    process     text NOT NULL,
    label       text NOT NULL DEFAULT '',
    outcome     text NOT NULL,                  -- ok | skipped | retry | failed | unfinished
    count       bigint NOT NULL,
    total_ms    bigint NOT NULL,
    max_ms      bigint NOT NULL,
    buckets     bigint[] NOT NULL,
    tokens_in   bigint NOT NULL DEFAULT 0,
    tokens_out  bigint NOT NULL DEFAULT 0,
    events      bigint NOT NULL DEFAULT 0,
    bytes       bigint NOT NULL DEFAULT 0,
    chars       bigint NOT NULL DEFAULT 0,
    row_count   bigint NOT NULL DEFAULT 0,
    PRIMARY KEY (day, service, process, label, outcome)
);
CREATE INDEX process_figures_process ON process_figures (process, day);

-- `kind`: morning | weekly. The payload is the typed report of `server-common::api::reports`.
CREATE TABLE system_reports (
    id       bigserial PRIMARY KEY,
    kind     text NOT NULL,
    at       timestamptz NOT NULL DEFAULT now(),
    payload  jsonb NOT NULL
);
CREATE INDEX system_reports_kind ON system_reports (kind, id DESC);

-- One value per subject per UTC day, the last one written that day: `size:archive`,
-- `size:backups`, `size:exports`, `size:database`, `free:<volume>`, `total:<volume>`.
CREATE TABLE storage_samples (
    day      date NOT NULL,
    subject  text NOT NULL,
    bytes    bigint NOT NULL,
    at       timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (day, subject)
);

-- Runs once, on an empty data directory. The schema of `homedeck` is applied by the control
-- API's migrations; this only prepares what migrations cannot: a second database for
-- LiteLLM's spend logs (spec F-LLM-6) and the extensions in both.

CREATE DATABASE litellm OWNER homedeck;

\connect homedeck
CREATE EXTENSION IF NOT EXISTS vector;
CREATE EXTENSION IF NOT EXISTS pg_trgm;
CREATE EXTENSION IF NOT EXISTS unaccent;

#!/bin/sh
# LiteLLM reads keys from the environment; Docker secrets are files. A provider whose key
# file is empty is simply not configured (its calls fail and the router falls back).
set -eu
read_secret() { [ -s "/run/secrets/$1" ] && cat "/run/secrets/$1" || true; }

LITELLM_MASTER_KEY="$(read_secret litellm_key)"
GEMINI_API_KEY="$(read_secret gemini_api_key)"
GROQ_API_KEY="$(read_secret groq_api_key)"
OPENROUTER_API_KEY="$(read_secret openrouter_api_key)"
MISTRAL_API_KEY="$(read_secret mistral_api_key)"
PG_PASSWORD="$(read_secret pg_password)"
DATABASE_URL="postgresql://homedeck:${PG_PASSWORD}@postgres:5432/litellm"
export LITELLM_MASTER_KEY GEMINI_API_KEY GROQ_API_KEY OPENROUTER_API_KEY MISTRAL_API_KEY DATABASE_URL

exec litellm --config /app/config.yaml --port 4000

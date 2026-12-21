# syntax=docker/dockerfile:1.7
#
# The Python services of HomeDeck Server (spec §10.3): bot, enricher, vision, linker.
# python:3.12-slim + uv. `uv sync --frozen` once a lock is committed; until the first
# `uv lock` is run on a machine that can, the sync resolves versions at build time.

ARG PYTHON_VERSION=3.12
ARG PLAYWRIGHT_VERSION=v1.66.1-noble

FROM ghcr.io/astral-sh/uv:0.13 AS uv

FROM python:${PYTHON_VERSION}-slim AS base
COPY --from=uv /uv /usr/local/bin/uv
ENV UV_COMPILE_BYTECODE=1 \
    UV_LINK_MODE=copy \
    UV_PROJECT_ENVIRONMENT=/opt/venv \
    PATH=/opt/venv/bin:$PATH \
    PYTHONUNBUFFERED=1
RUN apt-get update \
 && apt-get install -y --no-install-recommends curl ca-certificates tzdata \
 && rm -rf /var/lib/apt/lists/* \
 && useradd --system --uid 10001 --home /home/homedeck --create-home --shell /usr/sbin/nologin homedeck
WORKDIR /app

FROM base AS deps
ARG PACKAGE
COPY server/python/ /app/
RUN --mount=type=cache,target=/root/.cache/uv \
    if [ -f uv.lock ]; then uv sync --frozen --no-dev --package "homedeck-${PACKAGE}"; \
    else uv sync --no-dev --package "homedeck-${PACKAGE}"; fi

FROM base AS bot
COPY --from=deps /opt/venv /opt/venv
COPY server/python/ /app/
USER homedeck
EXPOSE 8080
ENTRYPOINT ["python", "-m", "homedeck_bot"]

FROM base AS enricher
COPY --from=deps /opt/venv /opt/venv
COPY server/python/ /app/
# The model volume takes this folder's owner when it is created.
RUN install -d -o homedeck /models/hf
USER homedeck
EXPOSE 8080
ENTRYPOINT ["python", "-m", "homedeck_enricher"]

# OCR on the CPU (spec F-VI-1): Tesseract with Russian, Spanish and English.
FROM base AS vision
USER root
RUN apt-get update \
 && apt-get install -y --no-install-recommends tesseract-ocr tesseract-ocr-rus tesseract-ocr-spa tesseract-ocr-eng \
 && rm -rf /var/lib/apt/lists/*
COPY --from=deps /opt/venv /opt/venv
COPY server/python/ /app/
USER homedeck
EXPOSE 8080
ENTRYPOINT ["python", "-m", "homedeck_vision"]

# The linker runs on the official Playwright image (spec §10.3): one headless Chromium. The
# browser is installed for the Playwright version the lock resolves, so the two always match.
FROM mcr.microsoft.com/playwright/python:${PLAYWRIGHT_VERSION} AS linker
COPY --from=uv /uv /usr/local/bin/uv
ENV UV_COMPILE_BYTECODE=1 \
    UV_LINK_MODE=copy \
    UV_PROJECT_ENVIRONMENT=/opt/venv \
    PATH=/opt/venv/bin:$PATH \
    PYTHONUNBUFFERED=1
WORKDIR /app
COPY server/python/ /app/
RUN --mount=type=cache,target=/root/.cache/uv \
    if [ -f uv.lock ]; then uv sync --frozen --no-dev --package homedeck-linker; \
    else uv sync --no-dev --package homedeck-linker; fi \
 && python -m playwright install chromium \
 && useradd --system --uid 10001 --create-home --shell /usr/sbin/nologin homedeck
USER homedeck
EXPOSE 8080
ENTRYPOINT ["python", "-m", "homedeck_linker"]

# syntax=docker/dockerfile:1.7
#
# Every Rust service of HomeDeck Server, one target each (spec §10.3). The build context is
# the repository root: the server workspace reuses homedeck's library crates by path, and
# those resolve their inherited fields against the root workspace manifest.
#
# One builder stage compiles every binary once; BuildKit shares it between targets, and the
# cache mounts keep the registry and the target directory between builds. (cargo-chef, which
# the spec names, cannot skeletonise path dependencies outside the workspace root; the cache
# mounts give the same benefit without it.)

ARG RUST_VERSION=1.97.1
ARG CUDA_VERSION=12.6.3

FROM rust:${RUST_VERSION}-slim-bookworm AS builder
RUN apt-get update \
 && apt-get install -y --no-install-recommends pkg-config build-essential cmake clang \
 && rm -rf /var/lib/apt/lists/*
WORKDIR /src
COPY . .
WORKDIR /src/server
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/src/server/target \
    cargo build --release --bins $([ -f Cargo.lock ] && echo --locked) \
 && mkdir -p /out \
 && for bin in collector indexer control-api agent analytics transcriber hdctl; do \
        cp "target/release/$bin" /out/; \
    done

FROM debian:bookworm-slim AS runtime
RUN apt-get update \
 && apt-get install -y --no-install-recommends ca-certificates curl tzdata \
 && rm -rf /var/lib/apt/lists/* \
 && useradd --system --uid 10001 --home /nonexistent --shell /usr/sbin/nologin homedeck
COPY --from=builder /out/hdctl /usr/local/bin/hdctl
USER homedeck
EXPOSE 8080

# A new named volume takes the owner of the folder it covers: without this one the session
# folder belongs to root and the collector cannot save its sign-in.
FROM runtime AS collector
USER root
RUN install -d -o homedeck -m 700 /data/session
USER homedeck
COPY --from=builder /out/collector /usr/local/bin/collector
ENTRYPOINT ["/usr/local/bin/collector"]

FROM runtime AS indexer
COPY --from=builder /out/indexer /usr/local/bin/indexer
ENTRYPOINT ["/usr/local/bin/indexer"]

FROM runtime AS analytics
COPY --from=builder /out/analytics /usr/local/bin/analytics
ENTRYPOINT ["/usr/local/bin/analytics"]

FROM runtime AS agent
COPY --from=builder /out/agent /usr/local/bin/agent
ENTRYPOINT ["/usr/local/bin/agent"]

# The control API also runs nightly backups with pg_dump, which refuses a server newer than
# itself: the client comes from PostgreSQL's own repository, at the server's major version.
FROM runtime AS control-api
ARG PG_MAJOR=17
USER root
RUN apt-get update \
 && apt-get install -y --no-install-recommends gnupg \
 && install -d /usr/share/postgresql-common/pgdg \
 && curl -fsSL -o /usr/share/postgresql-common/pgdg/apt.postgresql.org.asc https://www.postgresql.org/media/keys/ACCC4CF8.asc \
 && echo "deb [signed-by=/usr/share/postgresql-common/pgdg/apt.postgresql.org.asc] https://apt.postgresql.org/pub/repos/apt bookworm-pgdg main" \
      > /etc/apt/sources.list.d/pgdg.list \
 && apt-get update \
 && apt-get install -y --no-install-recommends "postgresql-client-${PG_MAJOR}" \
 && apt-get purge -y gnupg && apt-get autoremove -y \
 && rm -rf /var/lib/apt/lists/*
USER homedeck
COPY --from=builder /out/control-api /usr/local/bin/control-api
ENTRYPOINT ["/usr/local/bin/control-api"]

# CrispASR for the processor: a machine without an NVIDIA card (owner decision 2026-12-20,
# Q71). The libraries are copied with their links, whose names the program asks for, and the
# build stops here if one is missing rather than at the first voice message. The default target in compose.yaml; compose.gpu.yaml switches to the CUDA one.
FROM debian:bookworm-slim AS crispasr-cpu
ARG CRISPASR_REPO=https://github.com/CrispStrobe/CrispASR.git
ARG CRISPASR_REF=v0.8.61
RUN apt-get update \
 && apt-get install -y --no-install-recommends git cmake build-essential ca-certificates \
 && rm -rf /var/lib/apt/lists/*
RUN git clone --depth 1 --recurse-submodules --shallow-submodules --branch "${CRISPASR_REF}" "${CRISPASR_REPO}" /crispasr
WORKDIR /crispasr
RUN cmake -B build -DCMAKE_BUILD_TYPE=Release \
 && cmake --build build --config Release --target crispasr-cli -j"$(nproc)" \
 && mkdir -p /opt/crispasr \
 && cp build/bin/crispasr /opt/crispasr/ \
 && find build \( -type f -o -type l \) -name '*.so*' -exec cp -P {} /opt/crispasr/ \; \
 && ! LD_LIBRARY_PATH=/opt/crispasr ldd /opt/crispasr/crispasr | grep 'not found'

FROM debian:bookworm-slim AS transcriber-cpu
RUN apt-get update \
 && apt-get install -y --no-install-recommends ca-certificates curl ffmpeg libgomp1 tzdata \
 && rm -rf /var/lib/apt/lists/* \
 && useradd --system --uid 10001 --home /nonexistent --shell /usr/sbin/nologin homedeck
COPY --from=crispasr-cpu /opt/crispasr /opt/crispasr
ENV LD_LIBRARY_PATH=/opt/crispasr \
    CRISPASR_BIN=/opt/crispasr/crispasr \
    FFMPEG_BIN=/usr/bin/ffmpeg
COPY --from=builder /out/transcriber /usr/local/bin/transcriber
USER homedeck
EXPOSE 8080
ENTRYPOINT ["/usr/local/bin/transcriber"]

# CrispASR built with CUDA for the RTX 3050 (spec F-TR-1). Under WSL2 the NVIDIA card is
# reliable through CUDA, not Vulkan, so the desktop's Vulkan builds are not used here.
FROM nvidia/cuda:${CUDA_VERSION}-devel-ubuntu24.04 AS crispasr
ARG CRISPASR_REPO=https://github.com/CrispStrobe/CrispASR.git
ARG CRISPASR_REF=v0.8.61
RUN apt-get update \
 && apt-get install -y --no-install-recommends git cmake build-essential ca-certificates \
 && rm -rf /var/lib/apt/lists/*
RUN git clone --depth 1 --recurse-submodules --shallow-submodules --branch "${CRISPASR_REF}" "${CRISPASR_REPO}" /crispasr
WORKDIR /crispasr
RUN cmake -B build -DGGML_CUDA=ON -DCMAKE_BUILD_TYPE=Release \
 && cmake --build build --config Release --target crispasr-cli -j"$(nproc)" \
 && mkdir -p /opt/crispasr \
 && cp build/bin/crispasr /opt/crispasr/ \
 && find build \( -type f -o -type l \) -name '*.so*' -exec cp -P {} /opt/crispasr/ \; \
 && ! LD_LIBRARY_PATH=/opt/crispasr ldd /opt/crispasr/crispasr | grep 'not found'

FROM nvidia/cuda:${CUDA_VERSION}-runtime-ubuntu24.04 AS transcriber
RUN apt-get update \
 && apt-get install -y --no-install-recommends ca-certificates curl ffmpeg tzdata \
 && rm -rf /var/lib/apt/lists/* \
 && useradd --system --uid 10001 --home /nonexistent --shell /usr/sbin/nologin homedeck
COPY --from=crispasr /opt/crispasr /opt/crispasr
ENV LD_LIBRARY_PATH=/opt/crispasr \
    CRISPASR_BIN=/opt/crispasr/crispasr \
    FFMPEG_BIN=/usr/bin/ffmpeg
COPY --from=builder /out/transcriber /usr/local/bin/transcriber
USER homedeck
EXPOSE 8080
ENTRYPOINT ["/usr/local/bin/transcriber"]

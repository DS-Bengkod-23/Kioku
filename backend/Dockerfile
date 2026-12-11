# Image Rust Kioku: worker latar (target `worker`) dan server API di port 8000 (target `api`).
# Stage dev: toolchain + libsndfile + ffprobe + font DejaVu, untuk `cargo test`.
FROM rust:1-trixie AS dev
RUN apt-get update && apt-get install -y --no-install-recommends libsndfile1-dev ffmpeg fonts-dejavu-core fonts-dejavu-extra \
    && rm -rf /var/lib/apt/lists/*
WORKDIR /repo/backend

FROM dev AS builder
COPY backend/ /repo/backend/
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/repo/backend/target \
    find kioku-*/src -name '*.rs' -exec touch {} + \
    && cargo build --release -p kioku-pipeline -p kioku-api \
    && cp target/release/kioku-pipeline target/release/kioku-eval target/release/kioku-api /usr/local/bin/

FROM debian:trixie-slim AS worker
RUN apt-get update && apt-get install -y --no-install-recommends libsndfile1 ffmpeg ca-certificates \
    && rm -rf /var/lib/apt/lists/*
WORKDIR /app
COPY --from=builder /usr/local/bin/kioku-pipeline /usr/local/bin/kioku-eval /usr/local/bin/
COPY backend/prompts/ /app/prompts/
ENV PROMPTS_DIR=/app/prompts
CMD ["kioku-pipeline"]

FROM debian:trixie-slim AS api
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates fonts-dejavu-core fonts-dejavu-extra \
    && rm -rf /var/lib/apt/lists/*
WORKDIR /app
COPY backend/assets/ /app/assets/
COPY --from=builder /usr/local/bin/kioku-api /usr/local/bin/kioku-api
EXPOSE 8000
CMD ["kioku-api"]

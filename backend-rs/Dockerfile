# Image Rust Kioku: worker latar (target `runtime`) dan server API di port 8000 (target `gateway` / `api`).
# Stage dev: toolchain + libsndfile + ffprobe + font DejaVu, untuk `cargo test`.
FROM rust:1-trixie AS dev
RUN apt-get update && apt-get install -y --no-install-recommends libsndfile1-dev ffmpeg fonts-dejavu-core fonts-dejavu-extra \
    && rm -rf /var/lib/apt/lists/*
WORKDIR /repo/backend-rs

FROM dev AS builder
COPY backend-rs/ /repo/backend-rs/
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/repo/backend-rs/target \
    find kioku-*/src -name '*.rs' -exec touch {} + \
    && cargo build --release -p kioku-pipeline -p kioku-api \
    && cp target/release/kioku-pipeline target/release/kioku-api /usr/local/bin/

FROM debian:trixie-slim AS runtime
RUN apt-get update && apt-get install -y --no-install-recommends libsndfile1 ffmpeg ca-certificates \
    && rm -rf /var/lib/apt/lists/*
COPY --from=builder /usr/local/bin/kioku-pipeline /usr/local/bin/kioku-pipeline
COPY ml/prompts/ /app/ml/prompts/
ENV PROMPTS_DIR=/app/ml/prompts
CMD ["kioku-pipeline"]

FROM debian:trixie-slim AS gateway
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates fonts-dejavu-core fonts-dejavu-extra \
    && rm -rf /var/lib/apt/lists/*
WORKDIR /app
COPY backend-rs/assets/ /app/assets/
COPY --from=builder /usr/local/bin/kioku-api /usr/local/bin/kioku-api
EXPOSE 8000
CMD ["kioku-api"]

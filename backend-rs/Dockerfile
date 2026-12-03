# Image Rust Kioku: worker pipeline rekaman (Tahap 1, target `runtime`) dan gateway
# di port 8000 (Tahap 2–3, target `gateway`).
# Stage dev: toolchain + libsndfile (FFI, versi sama dengan soundfile Python: 1.2.2) + ffprobe, untuk `cargo test`.
FROM rust:1-trixie AS dev
RUN apt-get update && apt-get install -y --no-install-recommends libsndfile1-dev ffmpeg \
    && rm -rf /var/lib/apt/lists/*
WORKDIR /repo/backend-rs

FROM dev AS builder
COPY backend-rs/ /repo/backend-rs/
# touch: cargo memakai waktu modifikasi file; dengan cache target, source yang diedit
# SEBELUM build terakhir selesai bisa dianggap "sudah dikompilasi" → binary basi.
# Paksa crate Kioku selalu dikompilasi ulang (dependensi tetap dari cache).
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/repo/backend-rs/target \
    find kioku-*/src -name '*.rs' -exec touch {} + \
    && cargo build --release -p kioku-pipeline -p kioku-gateway \
    && cp target/release/kioku-pipeline target/release/kioku-gateway /usr/local/bin/

FROM debian:trixie-slim AS runtime
RUN apt-get update && apt-get install -y --no-install-recommends libsndfile1 ffmpeg ca-certificates \
    && rm -rf /var/lib/apt/lists/*
COPY --from=builder /usr/local/bin/kioku-pipeline /usr/local/bin/kioku-pipeline
COPY ml/prompts/ /app/ml/prompts/
ENV PROMPTS_DIR=/app/ml/prompts
CMD ["kioku-pipeline"]

# Gateway: proxy ke FastAPI + rute kioku-api (Postgres, MinIO/R2, SMTP, sertifikat Google lewat
# HTTPS). ca-certificates untuk koneksi TLS ke luar (R2, Gmail, googleapis.com).
FROM debian:trixie-slim AS gateway
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates     && rm -rf /var/lib/apt/lists/*
COPY --from=builder /usr/local/bin/kioku-gateway /usr/local/bin/kioku-gateway
EXPOSE 8000
CMD ["kioku-gateway"]

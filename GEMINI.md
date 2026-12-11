# Project Overview & Guidelines

## 1. Summary & Architecture
- **Description**: **Kioku** is a self-hosted, end-to-end offline meeting management application covering meeting scheduling, email invitations with QR/magic-link check-in, manual and self-service attendance, audio upload or live chunked browser recording, Gemini API transcription/diarization/summarization/action-item extraction, notulen review/editing, and PDF notulen distribution via threaded email (plus optional Google SSO and Google Calendar sync).
- **Architecture**: Docker Compose multi-service architecture with a Next.js 14 frontend, a 100% Rust backend (`kioku-api` HTTP server + `kioku-pipeline` background worker), and self-hosted infrastructure (PostgreSQL 16, MinIO/R2 S3 storage, Mailhog/SMTP). Legacy Python services (`FastAPI`, `Celery`, `Alembic`) have been retired.
- **Key Directories**:
  - `backend/kioku-api/`: Standalone `axum` REST API server (`:8000`) with 55 business endpoints (`57` route table entries including `/api/v1/meetings` with and without trailing slash), built-in endpoints (`/health`, `/api/v1/config`, `/openapi.json`, `/docs`, `/redoc`), SQLx migrations, startup admin auto-seeder (`infra/seed.rs`), FastAPI-compatible validation/error formatting (`fastapi/`), PDF generation (`pdf/`), and regression tests (`tests/regression.rs`, `tests/mock_google/`).
  - `backend/kioku-pipeline/`: Background worker binary (`kioku-pipeline`) and ML evaluation CLI (`kioku-eval`). Claims PostgreSQL job rows with `FOR UPDATE SKIP LOCKED` + lease/heartbeat fencing, merges live recording chunks via `ffmpeg`, calls Gemini REST APIs, runs audio retention sweeps, and sends daily action-item reminder emails.
  - `backend/kioku-recording/`: Shared audio probing (`mp3`, `mp4`, `wav`, `m4a`), S3 helpers, chunk session validation, and atomic recording storage (`store_recording_result`).
  - `backend/kioku-common/`: Shared environment loader, `.env.example` validation (`oracle.rs`), Python-compatible formatting/JSON utilities (`pycompat.rs`, `pyjson.rs`), S3 client (`s3` feature), and SMTP mail helpers (`mail` feature).
  - `backend/migrations/`: Baseline SQLx PostgreSQL migrations (`0001_initial_schema.sql`: 15 enums, 15 tables).
  - `backend/prompts/`, `backend/assets/`, `backend/evaluation/`, `backend/testdata/`: Gemini prompt templates, PDF/OpenAPI assets, WER/F1 golden dataset (`sample_01..11`), and oracle audio/TLS test fixtures.
  - `frontend/`: Next.js 14 App Router application (`app/(auth)/`, `app/(main)/`, `app/admin/`, `app/check-in/[token]/`, `app/reset-password/[token]/`, `app/overview/`), React Query hooks (`hooks/`), Axios API client (`lib/api.ts`), and shared types (`types/index.ts`).
  - `docs/` & `plan/`: API contract (`docs/API_CONTRACT.md`), PRD, ML interface, specs, and handoff documents.
  - `scripts/`: Windows helper script (`scripts/make.bat`) mirroring core `Makefile` targets.

## 2. Tech Stack & Dependencies
- **Language & Runtime**:
  - Backend: Rust (edition 2021, built on `rust:1-trixie`, deployed on `debian:trixie-slim` with `ffmpeg`, `libsndfile1`, `fonts-dejavu-core`, `fonts-dejavu-extra`).
  - Frontend: TypeScript `^5`, React `^18`, Node.js 20 (`node:20-alpine`).
- **Frameworks & Libraries**:
  - Backend: `axum 0.8`, `tokio 1`, `sqlx 0.8` (PostgreSQL 16), `aws-sdk-s3 1`, `lettre 0.11`, `reqwest 0.12` (`rustls-tls`), `pdf-writer 0.15`, `bcrypt 0.17`, `serde`/`serde_json 1`, `qrcode 0.14`, `speedate =0.17.0`.
  - Frontend: Next.js `14.2.35`, Tailwind CSS `^4.3.0` (`@tailwindcss/postcss`), `shadcn ^4.8.2` (`radix-vega` style), `@tanstack/react-query ^5.100.14`, `axios ^1.16.1`, `lucide-react ^1.17.0`, `sonner ^2.0.7`.
  - Infrastructure: Docker Compose (`postgres:16`, `minio`, `mailhog`, `adminer`).
- **Package Manager**: Cargo (`--offline` in Docker dev container for tests) for `backend/`; `npm` (`package-lock.json`) for `frontend/`.

## 3. Developer Commands
- **Install / Initialize**:
  - `make init` (or `scripts\make.bat init` on Windows) — creates `.env` from `.env.example` without overwriting an existing `.env`.
  - Frontend local deps (optional outside Docker): `cd frontend && npm ci`
- **Dev / Run**:
  - `make up` — start all containers (`docker compose up -d`)
  - `make build` — rebuild images and start all services
  - `make build-api` / `make build-worker` / `make build-frontend` — rebuild and restart an individual service
  - `make logs` / `make logs-api` / `make logs-worker` — tail container logs
  - `make down` / `make down-v` — stop services (or wipe DB/MinIO volumes)
  - Note: `.env` changes for `backend-api` and `pipeline-worker` apply via `docker compose up -d backend-api pipeline-worker` (no rebuild); `NEXT_PUBLIC_*` / `GOOGLE_CLIENT_ID` changes require `make build-frontend`.
- **Build**:
  - Backend release binaries: built via `backend/Dockerfile` (`make build-api` / `make build-worker`)
  - Frontend production build: `make build-frontend` (or `cd frontend && npm run build`)
- **Test**:
  - `make test-unit` (or `scripts\make.bat test-unit`) — builds `kioku-rs-dev` and runs `cargo test --offline --workspace` (no DB required)
  - `make test` — starts `postgres`, `minio`, `mailhog` and runs workspace unit tests + `--ignored --test-threads=1` integration tests against `TEST_DATABASE_URL` (`meetmate_test`)
  - `make eval` — runs `kioku-eval` against `backend/evaluation/golden_dataset/` (WER & Action Item F1)
- **Lint / Format**:
  - `make pre-commit` (or `scripts\make.bat pre-commit`) — runs `.pre-commit-config.yaml` (`pre-commit run --all-files`)
  - Frontend explicit checks (run from `frontend/`): `npm run lint` and `npx tsc --noEmit` (note: `frontend/next.config.mjs` enables `eslint.ignoreDuringBuilds` and `typescript.ignoreBuildErrors`, so run these manually before finishing frontend changes).

## 4. Coding Conventions & Standards
- **Centralized Configuration**: Every tunable setting belongs in root `.env` (documented in `.env.example`). Any key added to `DEFAULTS`/`REQUIRED_KEYS` in `backend/kioku-api/src/config.rs` or `backend/kioku-pipeline/src/config.rs` must also be documented in `.env.example` (verified by `kioku_common::oracle::assert_documented_in_env_example`). Non-secret frontend runtime limits are exposed through `PublicConfig` (`GET /api/v1/config`) and `frontend/types/index.ts`.
- **Backend HTTP & Error Handling**:
  - Preserve FastAPI-compatible JSON error shapes (`{"detail": ...}`) via `ApiError` (`backend/kioku-api/src/fastapi/error.rs`), mapping SQLSTATE class `23` errors to `409 Conflict` (`ApiError::Integrity`).
  - Serve `/api/v1/meetings` and `/api/v1/meetings/` directly without `307` redirects; preserve `405` + `Allow` vs `404` behavior in `http.rs` and `routes.rs`.
  - Worker job errors classify permanent vs retryable failures in `backend/kioku-pipeline/src/errors.rs` (`ErrorKind`) and use heartbeat lease extension + `SIGTERM` `give_back` to avoid losing retry budget.
- **Database & Migrations**: Migrations in `backend/migrations/` must remain idempotent (`IF NOT EXISTS`, `DO $$ ... EXCEPTION WHEN duplicate_object`) and run automatically via `sqlx::migrate!`. Admin seeding in `backend/kioku-api/src/infra/seed.rs` never overwrites existing user passwords, names, or `email_verified_at`, and never demotes roles.
- **Frontend Patterns & Styling**:
  - Use the Tailwind v4 `"Tinta & Stempel"` `@theme` design tokens in `frontend/app/globals.css` (`brand-*`, `seal-*`, `ink-*`) rather than hardcoding raw hex, `indigo-*`, or `slate-*` classes.
  - Keep `frontend/types/index.ts` and `frontend/lib/api.ts` synchronized with backend API contracts (`docs/API_CONTRACT.md`).
  - Use `readUserProfile()` and `extractApiError()` in `frontend/lib/utils.ts` for resilient localStorage parsing and FastAPI error extraction, and date helpers (`isDateOverdue`, `daysUntil`) that anchor to local midnight.
- **Windows `Makefile` Compatibility**: On Windows, `make` executes recipes via `cmd.exe`; avoid bash-only syntax (`VAR=x cmd`, `[ -f ... ]`) in `Makefile` and keep `scripts/make.bat` aligned when adding common commands.

## 5. Agent Constraints & Guardrails
- Do not commit, print, or hardcode secrets or `.env` values; never expose secrets through `GET /api/v1/config`.
- Never run integration tests against the development `meetmate` database; `TEST_DATABASE_URL` must end with `_test` (e.g., `meetmate_test`).
- Never push directly to `main`; use `feature/<role>-<name>` branches and keep `main` deployable.
- Maintain existing unit/oracle/integration test coverage (especially `.env.example` parity and route/validation tests) when modifying backend modules.
- Preserve existing comments and docstrings unrelated to your changes.

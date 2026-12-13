# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## Project Overview

Kioku is a self-hosted meeting management app covering scheduling → email invitations → attendance check-in → audio upload / live browser recording → Gemini transcription & summarization → notulen PDF distribution. Infrastructure (DB, storage, email) is self-hosted; transcription and summarization go through the Gemini API.

The backend is **100% Rust** (`backend/` workspace). Python (`FastAPI`, `Celery`, `Beat`, `Redis`, `Alembic`, `ml/`, `parity/`) has been retired completely in Stage 8.

**Team:** Audi (Backend & ML), Helena (Frontend)

---

## Development Commands

Everything runs inside Docker — no local Rust or Node.js installation is required.

### Start / Build / Reset
```bash
make up          # start all containers
make build       # rebuild images and start
make down        # stop containers
make down-v      # stop containers AND wipe volumes (fresh DB)
```

### Logs & Per-Service Rebuild
```bash
make logs
make logs-api       # backend-api logs
make logs-worker    # pipeline-worker logs
make build-api      # rebuild & restart backend-api only
make build-worker   # rebuild & restart pipeline-worker only
make build-frontend # rebuild & restart frontend only
```

### Database Migrations (`sqlx`)
Migrations live in `backend/migrations/` (baseline `0001_initial_schema.sql`: 15 PostgreSQL enums, 15 tables, constraints, and indexes). `backend-api` runs `sqlx::migrate!("../migrations")` automatically at startup — a failed migration intentionally stops the container.

### Tests & ML Evaluation
```bash
make test-unit   # cargo test --offline --workspace (116 unit/oracle tests, no DB needed)
make test        # unit tests + --ignored integration tests against meetmate_test (Postgres + MinIO + Mailhog + MockGoogle)
make eval        # run kioku-eval against backend/evaluation/golden_dataset/ (WER + Action Item F1)
make pre-commit  # run pre-commit hooks
```
- **Test DB safety:** Integration tests require `TEST_DATABASE_URL` ending with `_test` (`meetmate_test`) and refuse any other DB name so `meetmate` dev DB is never touched.
- **Windows `make` note:** `make` on this machine executes recipes via `cmd.exe` (avoid bash syntax like `VAR=x cmd` or `if [ -f ... ]` in `Makefile`).

### Bootstrap Admin / Superadmin
Automatic at every `backend-api` startup via `SUPERADMIN_*` / `ADMIN_*` in `.env` (`backend/kioku-api/src/infra/seed.rs`):
- Missing email → created verified (`auth_provider = 'local'`, bcrypt cost 12)
- Existing email → **password, name, and `email_verified_at` are never overwritten**
- Existing role lower than target → promoted and logged to `audit_logs` (`actor_id = NULL`, `promote_user`)
- Existing role equal or higher → untouched (seeder never demotes)
- Half-filled pairs or unexpected errors log to stderr and never block API startup.

---

## Configuration — One Place for Every Setting

Every tunable value lives in the root `.env` (template: `.env.example`).
To add a new setting:
1. Add its default (or required key) to `DEFAULTS`/`REQUIRED_KEYS` in `backend/kioku-api/src/config.rs` and/or `backend/kioku-pipeline/src/config.rs`.
2. Document it in `.env.example` (`settings_documented_in_env_example` unit test fails if omitted).
3. If the frontend needs it, expose it via `PublicConfig` (`GET /api/v1/config`) and `frontend/types/index.ts`. Never expose secrets in `GET /api/v1/config`.

Apply `.env` changes: `docker compose up -d backend-api pipeline-worker` (no rebuild). Only `NEXT_PUBLIC_*` / `GOOGLE_CLIENT_ID` require `make build-frontend`.

---

## Architecture

### Service Map
| Service | Port | Purpose |
|---|---|---|
| `frontend` (Next.js) | 3000 | Web UI |
| `backend-api` (`kioku-api`) | 8000 | REST API (55 endpoints), `/docs`, `/redoc`, `/openapi.json`, migrations, auto-seeder |
| `pipeline-worker` (`kioku-pipeline`) | — | Async Gemini pipeline, live recording finalize/sweep, audio retention, daily reminders |
| `postgres` (PostgreSQL 16) | 127.0.0.1:5432 | Primary DB + job queue (`FOR UPDATE SKIP LOCKED`) |
| `minio` | 127.0.0.1:9000/9001 | Local S3-compatible object storage (prod: Cloudflare R2) |
| `mailhog` | 1025 / 8025 | Dev SMTP & webmail UI |
| `adminer` | 127.0.0.1:8080 | DB viewer |

### Backend Workspace (`backend/`)
- `kioku-common/` — `env::Env`, `oracle` (`.env.example` check), `pycompat` (`round2`, `fromisoformat`, `py_format`, `py_strip`, `py_quote`, `parse_qsl`, `py_html_escape`), `pyjson` (CPython-exact JSON parser/serializer), `s3`, `mail`
- `kioku-recording/` — `probe` (MP3/MP4/WAV audio validation & duration), `storage` (S3 helpers), `store::store_recording_result`, `session` (chunk keys & contiguous prefix)
- `kioku-api/` — Standalone `axum` HTTP server (`main.rs`, `http.rs`, `cors.rs`, `client_ip.rs`, `docs.rs`), `fastapi/` validation & error shaping, `security/` (JWT, bcrypt, Google SSO, rate limiter), `infra/` (DB migrations, seed, S3, mail, Calendar sync, QR, image check), `pdf/` (fpdf2-compatible DejaVu Serif generator), `handlers/` (55 endpoints), and `tests/regression.rs` + `tests/mock_google/`
- `kioku-pipeline/` — Background worker (`main.rs`, `pipeline.rs`, `gemini.rs`, `db.rs` with lease fencing + `give_back` on SIGTERM, `recordings.rs` finalize/sweep/retention, `reminders.rs` daily UTC scheduler) and `bin/kioku-eval.rs` (`eval.rs` WER/F1)
- `migrations/` — `0001_initial_schema.sql`
- `prompts/` — `transcribe.txt`, `summary.txt`, `action_items.txt`
- `assets/` — `logo.png`, `openapi.json`
- `evaluation/` — `golden_dataset/sample_01..11/`, `results.json`
- `testdata/` — `oracle/oracle.json`, `oracle/audio/*`, `google_test_cert.pem`, `tiny.m4a`

### HTTP Contract Highlights
- `/api/v1/meetings` (without trailing slash, called by `frontend/lib/api.ts`) and `/api/v1/meetings/` are both served directly without `307` redirects.
- CORS preflight (`OPTIONS` + `Origin` + `Access-Control-Request-Method`) is handled globally like Starlette `CORSMiddleware`.
- Unknown methods on known routes (including `HEAD` and non-preflight `OPTIONS`) return `405 Method Not Allowed` with `Allow` header; unknown paths return `404 Not Found`.
- `API_TRUSTED_PROXIES` governs `X-Forwarded-For`/`-Proto` trust for per-IP rate limiting (e.g. Caddy on VPS).

### Data Flow & Background Jobs
1. **Upload / Live Recording:** `POST /meetings/:id/recording` or `recording/sessions/:sid/finish` writes a `queued` row in `recordings` (or `finalizing` in `recording_sessions`).
2. **Worker (`pipeline-worker`):**
   - Claims `finalizing` sessions via `FOR UPDATE SKIP LOCKED` + `finalize_claim` UUID fencing, merges chunks and converts to m4a via `ffmpeg` (1 at a time), then calls `store_recording_result` atomically.
   - Claims `queued` recordings via `FOR UPDATE SKIP LOCKED` with lease + heartbeat (`PIPELINE_HEARTBEAT_SECONDS < PIPELINE_LEASE_SECONDS`), runs Gemini transcribe → summary → action items, and saves results in one transaction. On SIGTERM, active attempts are handed back (`give_back`) without consuming retry budget.
   - Periodic sweep (`RECORDING_SWEEP_INTERVAL_MINUTES`) abandons idle sessions, cleans expired failed sessions, and deletes old audio files (`RECORDING_AUDIO_RETENTION_DAYS`, setting `recordings.audio_deleted_at` so `GET .../audio` returns `410`).
   - Daily scheduler sends action item reminder emails at `ACTION_ITEM_REMINDER_HOUR_UTC` UTC.
3. **Notulen & Calendar:** Publishing/resending notulen locks the `meetings` row `FOR UPDATE`, creates a `NotulenVersion`, and spawns a background task to render the PDF once and send threaded emails. Google Calendar push sync runs per-participant in the background with a per-meeting lock; OAuth callback binds `state` JWT to the browser `access_token` cookie.

---

## Frontend Structure (`frontend/`)

- `app/` — Next.js 14 App Router (`(auth)/`, `meetings/`, `check-in/[token]/`, `action-items/`, `admin/`)
- `lib/api.ts` — Axios instance (`NEXT_PUBLIC_API_URL`, default `http://localhost:8000/api/v1`)
- `components/ui/` — shadcn auto-generated

---

## Git Workflow

- Branch naming: `feature/<role>-<name>`
- Never push directly to `main`; `main` must always be deployable.

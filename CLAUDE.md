# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## Project Overview

Kioku is a self-hosted meeting management app. It covers the full meeting lifecycle: scheduling → email invitations → attendance check-in → audio upload → ML transcription/summarization → notulen distribution. Infrastructure (DB, storage, email) is self-hosted. Transcription and summarization go through a cloud LLM API (Gemini by default, OpenAI optional; see "ML Pipeline Setup" below), so audio and transcript text are **not** kept fully on-machine. Speaker labels come from Gemini itself when `LLM_PROVIDER=gemini`; with other providers they come from optional local diarization via pyannote.audio (only installed when `INSTALL_LOCAL_DIARIZATION=true`).

**Team:** Audi (Backend), Helena (Frontend), Azmi (ML)

---

## Development Commands

We use a fully dockerized workflow. You do not need to install Python or Node.js locally.

### Start Everything (Frontend, Backend API, ML Celery Worker, Postgres, Redis, MinIO, Mailhog)
```bash
make up
```
This builds all Docker images and starts them in the background.

To rebuild containers after changing `requirements.txt` or `package.json`:
```bash
make build
```

### Database Migrations
```bash
make migrate   # runs `alembic upgrade head` inside the backend-api container
```
Usually unnecessary — backend-api already runs `alembic upgrade head` on every container start (see `backend/Dockerfile.api`). Keep using `make migrate` when you want to apply a migration without restarting the container.

Create a new migration after changing SQLAlchemy models:
```bash
docker compose exec backend-api alembic revision --autogenerate -m "description"
make migrate
```

**Alembic + PostgreSQL enum pattern:** Jangan pakai `sa.Enum()` di dalam `op.create_table()` untuk kolom enum. `sa.Enum` mengabaikan `create_type=False`, sehingga SQLAlchemy mencoba membuat ulang tipe yang sudah ada dan melempar `DuplicateObject`. Pola yang benar:

```python
# 1. Buat semua enum type di awal upgrade() dengan checkfirst=True
postgresql.ENUM("foo", "bar", name="myenum").create(op.get_bind(), checkfirst=True)

# 2. Pakai postgresql.ENUM(create_type=False) di dalam create_table
sa.Column("col", postgresql.ENUM("foo", "bar", name="myenum", create_type=False))
```

### Logs
```bash
make logs         # all logs
make logs-api     # backend API logs
make logs-worker  # celery worker logs
```

### Reset Database
```bash
make down-v   # stops all containers AND deletes volumes (full DB wipe)
```
Run `make up && make migrate` after this to start fresh.

### Pre-commit
```bash
make pre-commit   # runs pre-commit hooks against all files manually
```

### Backend Tests
```bash
make test   # runs pytest inside the backend-api container
```
Tests run against a separate `<db>_test` Postgres database (auto-created and migrated to head on first run, same container as dev) — never the dev database. After adding `pytest`/`httpx` or other new backend deps, rebuild first: `docker compose build backend-api`.

### Bootstrap Admin / Superadmin

Automatic, via `SUPERADMIN_*` / `ADMIN_*` in `.env` — no command needed. The backend-api container runs `alembic upgrade head` then `python -m app.services.seed` before uvicorn (see `backend/Dockerfile.api`), so the accounts exist as soon as `make up` finishes, including after a `make down-v` wipe.

```env
SUPERADMIN_EMAIL=super@kioku.test
SUPERADMIN_PASSWORD=ganti-ini
ADMIN_EMAIL=admin@kioku.test
ADMIN_PASSWORD=ganti-ini
```

Each email/password pair is optional; if only one half of a pair is set, that pair is skipped with a warning. Names are fixed (`Super Admin`, `Admin`) and can be changed from the profile page. Applying a change to these variables only needs a restart (`docker compose up -d backend-api`), not a rebuild — `.env` is read at container start.

Seeding rules (`backend/app/services/seed.py`), designed to be safe to re-run on every boot:
- Email not present → account created
- Email already present → **password and name are never overwritten**
- Existing role lower than the seeded role → promoted, and written to `AuditLog` with `actor_id = NULL` (system action). This is also how you turn an account that already self-registered as `user` into a superadmin.
- Existing role equal or higher → left alone; **the seeder never demotes**
- New accounts are created verified; an existing **unverified** account is promoted but stays unverified (the seeder doesn't prove the address), so its owner still has to click the verification link (or re-register / log in with Google) before logging in

A half-filled pair or an unexpected seeder error never blocks startup — the seeder logs `[seed] ... dilewati` / `DILEWATI` to stderr and the API boots normally. A failed migration *does* stop the container, deliberately.

`backend/scripts/seed_admin.py` still exists for creating a one-off superadmin without putting its password in `.env`; unlike the auto-seeder it refuses if the email already exists. Promote/demote after bootstrap is normally done via `PATCH /admin/users/:id/role` (superadmin only) or the `/admin/users` page.

### Frontend Commands (if needed locally)
Adding shadcn components is still done from inside the frontend folder (requires local Node.js):
```bash
cd frontend
npx shadcn-ui@latest add <component-name>
```

### Configuration — one place for every setting

**Every tunable value lives in the root `.env`** (template: `.env.example`, which documents each setting). Never hardcode a limit, timeout, retry count, model name, polling interval or similar number in code, and never create another `.env` file (`backend/.env`, `frontend/.env.local`) — the backend only reads the root one.

To add a new setting:
1. Add the field (with its default) to `Settings` in `backend/app/config.py` — this is the only place a default may live.
2. Document it in `.env.example` (`backend/tests/test_env_example.py` fails if you forget).
3. Read it through `settings.X` in backend code.
4. If `ml/` needs it: add the name to `_ML_ENV_KEYS` in `backend/app/tasks/process_recording.py`, and read it in ML with `require_env("X")` from `ml/env.py` (no defaults inside `ml/`; it must not import backend code).
5. If the frontend needs it: add it to `PublicConfigResponse` (`schemas/config.py`) + `routers/config.py` + `AppConfig` in `frontend/types/index.ts`, and read it via `useAppConfig()`. `GET /api/v1/config` has no auth, so **never expose secrets there** (`test_public_config.py` pins the exact field list). Don't duplicate the value as a frontend constant.

Apply a change: `docker compose up -d backend-api celery-worker celery-beat` (no rebuild). Only `NEXT_PUBLIC_*` values need `docker compose up -d --build frontend`, because Next.js inlines them at build time.

### ML Pipeline Setup
Transcription, summary, and action item extraction run on a switchable LLM provider — **Gemini** (default, what production runs) or **OpenAI**. Toggle via `LLM_PROVIDER` in `.env`, then `docker compose build celery-worker && docker compose up -d celery-worker` to apply:
```env
LLM_PROVIDER=gemini   # or 'openai'

OPENAI_API_KEY=...
OPENAI_TRANSCRIBE_MODEL=whisper-1
OPENAI_MODEL=gpt-4o-mini

GEMINI_API_KEY=...
GEMINI_MODEL=gemini-3.1-flash-lite
```
`gemini-3.1-flash-lite` had a reported upstream bug returning `500 INTERNAL` on audio input (June 2026); production currently runs it fine, but if audio transcription starts failing with that error, suspect the model first and try another `GEMINI_MODEL`. OpenAI is not used right now (its billing ran out), and `whisper-1` is scheduled to be retired by OpenAI on 2027-02-26. 
**Diarization is provider-dependent and optional.** With `LLM_PROVIDER=gemini`, `diarize()` returns `[]` immediately (Gemini labels speakers in the transcription prompt) and torch/pyannote are never touched. With any other provider it needs local pyannote.audio, which is installed into the `celery-worker` image only when `INSTALL_LOCAL_DIARIZATION=true` (default `false`; packages in `ml/requirements-diarization.txt`). This is a **build-time** switch, not a runtime one: after changing it run `make build`. If a non-Gemini provider runs without it installed, the recording fails with a clear `PermanentMLError`, not a silent `SPEAKER_00`. It is the one setting that is *not* a field in `config.py` (it is a Docker build arg, passed via `docker-compose.yml`), but it is still documented in `.env.example`.

---

## Architecture

### Service Map

| Service | Port | Purpose |
|---|---|---|
| Frontend (Next.js) | 3000 | UI |
| Gateway (Rust) | 8000 | Public API entry: answers routes in `GATEWAY_RUST_ROUTES`, forwards the rest to FastAPI (docs at /docs still work) |
| Backend (FastAPI) | 127.0.0.1:8001 | REST API behind the gateway; host port only for local debugging |
| Celery Worker | — | Async ML processing |
| PostgreSQL | 5432 | Primary DB |
| Redis | 6379 | Celery broker + result backend |
| MinIO | 9000/9001 | Local file storage (S3-compatible) |
| Mailhog | 8025 | Email preview in dev |

### Data Flow for Recording Processing

1. Organizer uploads audio → `POST /meetings/:id/recording`
2. Backend saves file to MinIO, enqueues Celery task
3. Celery worker calls ML pipeline in sequence:
   - `transcribe(audio_path)` → OpenAI Whisper API or Gemini API, depending on `LLM_PROVIDER`
   - `diarize(audio_path)` → skipped (`[]`) when `LLM_PROVIDER=gemini`; otherwise pyannote.audio, local, requires `INSTALL_LOCAL_DIARIZATION=true`
   - `merge_transcript_diarization(transcript, diarization)`
   - `extract_summary(transcript_text)` → OpenAI or Gemini, depending on `LLM_PROVIDER`
   - `extract_action_items(transcript_text, participant_names)` → OpenAI or Gemini, depending on `LLM_PROVIDER`
4. Results saved to DB (Transcript, Summary, ActionItem tables)
5. Notulen disimpan sebagai draft (`meetings.notulen_status = draft`); email + PDF dikirim saat organizer publish (`send_notulen_task`)

Frontend polls `GET /meetings/:id/recording/status` every `RECORDING_POLL_INTERVAL_SECONDS` (default 3) until status is `completed` or `failed`.

**`ProcessingStatus` pipeline stages** (in order): `queued` → `transcribing` → `diarizing` → `extracting` → `completed` | `failed` (nilai enum `sending_email` masih ada di DB tapi tidak dipakai lagi). Individual step completion is tracked in `recording.processing_steps` (JSONB). On failure, `recording.error_message` contains the reason.

### Live Recording (browser → chunks → m4a)

The organizer can record in the browser instead of uploading a file. The browser sends small chunks (`RECORDING_CHUNK_SECONDS`, exposed via `GET /config`), and on "Selesai" a Celery worker merges them, converts **once** to m4a with ffmpeg, and hands the result to `recording_service.store_recording_result` — the same path manual upload uses (size/duration validation, replacement of the old recording, attendance lock, `queued` row, `process_recording_task`). Logic: `services/recording_session.py`; tasks: `tasks/recording_session.py`; table `recording_sessions` (`models/recording_session.py`).

Endpoints under `/api/v1/meetings/:id/recording/sessions` (organizer only):
- `POST` → 201 `{session_id, status}`
- `PUT /:sid/chunks/:index` — **raw bytes body, not multipart**; resending an index overwrites it (idempotent) → `{chunk_count}`
- `POST /:sid/finish` `{total_chunks}` → 202. 409 with `missing_indices` if chunks are missing; idempotent on `finalizing`/`finalized`; on `failed` it retries
- `GET /:sid` → `{session_id, status, chunk_count, error_message}`

Rules worth knowing:
- Status is plain text: `recording` → `finalizing` → `finalized` | `failed` | `abandoned`. A partial unique index allows only **one** `recording`/`finalizing` session per meeting.
- 409 bodies carry extra fields as **siblings of `detail`** (`{"detail": "...", "session_id": "...", "chunk_count": N}`) via `DetailedHTTPException` (`exceptions.py`), so `extractApiError()` still reads a string `detail`.
- Chunks live at `recording-sessions/{session_id}/{index:06d}` and are merged byte-by-byte before conversion — only the first chunk carries the container header, so a chunk can never be converted alone. Accepted types: `audio/webm`, `audio/ogg`, `audio/mp4` only (`video/*` → 400).
- ffmpeg exists **only in the worker image**, not `backend-api`. Tests therefore never run it: they use the `fake_storage` and `fake_converter` fixtures (`tests/conftest.py`, `tests/fixtures/tiny.m4a`). Real conversion was only verified manually against synthesized MediaRecorder-like files, not real browser captures.
- A Celery beat task (`sweep_recording_sessions_task`, every `RECORDING_SWEEP_INTERVAL_MINUTES`) does three things: an idle `recording` session (no chunk for `RECORDING_SESSION_ABANDON_MINUTES`) is finalized from its contiguous chunks 0..N (chunks after a gap are dropped), or marked `abandoned` if none are usable; a session stuck in `finalizing` for `RECORDING_FINALIZE_STALE_MINUTES` has its finalize re-queued (there is no attempt cap, so a file that always kills the worker is retried forever); a `failed` session older than `RECORDING_FAILED_RETENTION_HOURS` loses its chunks and becomes `abandoned`.
- Failure is never silent: `failed` + `error_message`, chunks kept for retry through `finish`. Finalize has no automatic retry.
- Settings (all in `.env`, see `.env.example`): `RECORDING_CHUNK_SECONDS`, `RECORDING_CHUNK_MAX_SIZE_MB`, `RECORDING_CHUNK_COUNT_TOLERANCE_PERCENT`, `RECORDING_SESSION_ABANDON_MINUTES`, `RECORDING_FINALIZE_STALE_MINUTES`, `RECORDING_FAILED_RETENTION_HOURS`, `RECORDING_SWEEP_INTERVAL_MINUTES`, `RECORDING_OUTPUT_SAMPLE_RATE`, `RECORDING_OUTPUT_BITRATE_KBPS`. `GET /config` exposes `recording_chunk_seconds` and `max_audio_duration_hours`.
- With `recordings` in `GATEWAY_RUST_ROUTES` all of the above runs in Rust instead (see "Rust API (rewrite Tahap 5)").
- After changing anything under `tasks/` or `worker.py`, rebuild **both** `celery-worker` and `celery-beat`: `docker compose build celery-worker && docker compose up -d celery-worker celery-beat`.

### Rust Pipeline Worker (rewrite Tahap 1)

The backend is being rewritten to Rust in stages; stage 1 moves recording processing (`process_recording` + `ml/` Gemini path) into `backend-rs/kioku-pipeline` (service `pipeline-worker`).
- **Switch:** `PIPELINE_ENGINE=python|rust` in `.env` (default `python`). `rust` → `store_recording_result` no longer calls Celery; the Rust worker claims `queued` recordings straight from the `recordings` table (`FOR UPDATE SKIP LOCKED`, lease in `pipeline_locked_until`, backoff in `pipeline_next_attempt_at`). Apply with `docker compose up -d backend-api celery-worker pipeline-worker` (no rebuild); flip it while no recording is being processed **or waiting** (`queued`, or in Rust backoff): nothing hands those over to the other engine, they resume only when the switch goes back. With `python` the Rust worker idles.
- **Parity is the contract:** `make parity` runs `parity/tests` (14 scenarios, mock Gemini in `parity/mock_gemini`, separate `meetmate_parity` DB) against Python, then Rust. Any change to pipeline behavior must keep both green. Python behavior the worker mimics exactly (`round(x, 2)`, `date.fromisoformat`, `str.strip`, `str.format`, CRLF prompt files) is pinned by `parity/oracle/oracle.json` (regenerate with `parity/oracle/gen_oracle.py`).
- **Deliberate differences from Python:** Gemini HTTP 429 is retried (Python: permanent); retry delays follow `PIPELINE_RETRY_BACKOFF_*` (Python's manual `self.retry()` ignores them and waits 180 s); a lost job can no longer leave a recording stuck.
- **Rules:** Alembic still owns the schema. Prompts live only in `ml/prompts/` (both engines read them). Rust config defaults must equal `config.py` (`config.rs` test checks the oracle). `ml/` Python stays for `ml/evaluation` and the `python` engine.
- **Lease fencing:** every lease, step and outcome write in `db.rs` is filtered by `pipeline_attempts = <this claim's fence>`, so an attempt whose lease expired cannot overwrite a newer claim. `pipeline_attempts` only ever goes up (one value per claim, and also when `claim` marks a recording failed for exhausted attempts, so the dead-looking last attempt is fenced off too) — never decrement it, or a stale attempt can match again; `save_results` locks the recording row first and writes results + meeting completion + the final `extract`/`completed` step in one transaction (a restart right after it can no longer leave a finished recording `extracting`). A stale write gets `ErrorKind::LeaseLost`, and a heartbeat (every `PIPELINE_HEARTBEAT_SECONDS`, which must be below `PIPELINE_LEASE_SECONDS` or the worker refuses to start) that updates 0 rows cancels its attempt.
- **Attempt budget:** attempt `PIPELINE_MAX_RETRIES + 1` is the last. If it dies mid-way (OOM, kill), `claim` marks the recording `failed` instead of claiming it forever. On SIGTERM a running attempt is handed back (`give_back`: lease released, `pipeline_givebacks + 1`), so restarts during deploy don't eat retries; the retry budget is `pipeline_attempts - pipeline_givebacks`, and a handed-back recording stays claimable even if it was on its first attempt. `process_recording_task` locks the row (`FOR UPDATE`) and skips recordings with `pipeline_attempts > 0` (already claimed by Rust).
- **Tests:** `cargo test` runs in the dev image: `docker build --target dev -t kioku-rs-dev -f backend-rs/Dockerfile .`, then run cargo in it with the repo mounted. The lease tests in `db.rs` need Postgres and are `#[ignore]`: run with `-- --include-ignored`, the container on the compose network, and `TEST_DATABASE_URL` pointing to `meetmate_parity` (they refuse any other database), plus `--test-threads=1` (some tests claim from the shared queue and would steal each other's rows). `ml/tests` runs in the `celery-worker` image. Shortcut for the whole workspace (without the ignored lease tests): `make rs-test`.
- **Shared crate:** `backend-rs/kioku-common` holds the Python-exact helpers (`pycompat`), the pydantic-style settings reader (`env::Env`) and the oracle default check; every Rust crate uses it.

### Rust Gateway (rewrite Tahap 2)

`backend-rs/kioku-gateway` (service `gateway`) owns host port 8000; FastAPI (`backend-api`) is only on the Docker network plus `127.0.0.1:8001`. This is the "strangler" for stages 3–7: a group of routes moves to Rust by adding its name to the switch, everything else keeps going to FastAPI unchanged. The frontend does not know the gateway exists.
- **Switch:** `GATEWAY_RUST_ROUTES` in `.env` (comma list, default empty = pure proxy). Groups today: `health` (`GET /health`), `config` (`GET /api/v1/config`), since Tahap 3 `auth`, `profile`, `admin`, since Tahap 4 `meetings`, `checkin`, `action_items`, since Tahap 5 `recordings`, since Tahap 6 `notulen`, and since Tahap 7 `calendar` (see "Rust API" below). With `health` native, `:8000/health` only means the gateway is up — FastAPI may be down or migrating; check `:8001/health` for that. Apply/roll back with `docker compose up -d gateway` (no rebuild). An unknown name makes the gateway refuse to start.
- **Routing rule:** `routes::decide` matches the exact path and only `GET` (plus a CORS preflight = `OPTIONS` with `Origin` **and** `Access-Control-Request-Method`, as in Starlette). HEAD, other methods and trailing slashes are proxied so FastAPI's 405/307 stay identical — do not switch to axum's `get()`, which answers HEAD by itself. A new group = a `RouteGroup` variant + paths in `decide` + parity cases.
- **Proxy:** hyper client (not reqwest: no path normalization, no redirect following), bodies streamed both ways (200 MB upload peaks ~22 MB RSS), original `Host` kept, hop-by-hop headers stripped. FastAPI unreachable/booting → `502 {"detail": "Server sedang tidak bisa dihubungi. ..."}`. `GATEWAY_UPSTREAM_POOL_IDLE_SECONDS` must stay below uvicorn's 5 s keep-alive.
- **Client IP:** slowapi rate limits use `request.client.host`, so backend-api runs with `FORWARDED_ALLOW_IPS=*` and the gateway **overwrites** `X-Forwarded-For`/`-Proto` with the client it resolved (`client_ip::resolve_client`). Headers sent by a client are ignored unless its IP is in `GATEWAY_TRUSTED_PROXIES` (e.g. Caddy on the VPS). Never publish backend-api's port beyond localhost: with `*` anyone reaching it directly can spoof their IP.
- **Native responses** must be byte-identical to FastAPI (compact JSON, same key order) and carry Starlette-compatible CORS (`cors.rs`, reference: Starlette 0.46 `CORSMiddleware` with `main.py`'s settings). Deliberate differences: no `server: uvicorn` header; 502 instead of connection refused.
- **Bypass entirely (emergency):** `API_PUBLISH=8000` and `GATEWAY_PUBLISH=127.0.0.1:8002` in `.env`, then `docker compose up -d backend-api gateway`. X-Forwarded-For is spoofable in that mode.
- **Parity:** `make parity-gateway` (also part of `make parity`) sends identical requests to `parity-api` (FastAPI), `parity-gw-proxy` (empty switch) and `parity-gw-native` (`health,config`) and requires identical status/headers/body; settings shared through the `x-parity-api-env` anchor. If a native case differs, FastAPI is the reference — fix Rust. Run make from Git Bash with `MSYS_NO_PATHCONV=1`.

### Rust API (rewrite Tahap 3: auth, profile, admin)

`backend-rs/kioku-api` (lib, mounted by the gateway) answers 20 endpoints when their group is in `GATEWAY_RUST_ROUTES`: `auth` = register, login, Google login, reset-password/confirm, verify-email/confirm + resend; `profile` = `GET/PATCH /auth/me`, `POST/DELETE /auth/me/avatar`; `admin` = all of `/admin/*`. Calendar endpoints (`/auth/google/calendar/*`, `/me/calendar-status`) moved in Tahap 7 (group `calendar`). Each group can be switched on/off alone (`docker compose up -d gateway`); a group only needs its own settings (DB + JWT for all, MinIO for `profile`, SMTP for `auth`/`profile`/`admin`/`meetings` — the first two send verification emails), so pure-proxy mode still starts without them.
- **Contract = byte-identical to FastAPI, errors included.** `kioku_api::fastapi` is a "FastAPI mini" reproducing FastAPI 0.115 + Pydantic 2.13 + Starlette: request order (JSON decode error → 422 *before* auth; multipart error → 400 before auth; then HTTPBearer/token/role; then path → query → body errors in one 422; then the slowapi rate limit; then logic), Pydantic error bodies (`type/loc/msg/input/ctx`), 409 for any SQLSTATE class 23, 429 `{"error": ...}`, and 500 as plain text **without** CORS headers. Only paths that match exactly (after uvicorn-style percent-decoding) and the exact method are claimed; 405/307/404 still come from FastAPI.
- **Python behaviour is copied, not approximated:** `kioku_common::pyjson` is a port of CPython 3.11 `json.loads(bytes)`/`json.dumps` (error messages and character positions end up in 422 bodies), JWTs follow python-jose (header order, lenient base64, `int()` on claims), bcrypt follows passlib (`$2b$` cost 12, 72-byte truncation, NUL/garbage hash → 500), the limiter follows slowapi fixed-window per (endpoint, IP), Google ID tokens follow google-auth (an empty `GOOGLE_CLIENT_ID` rejects every token), avatar checks follow Pillow 11 `open`+`verify` (PNG/JPEG incl. MPO detection/WEBP + decompression-bomb limit), multipart follows Starlette/python-multipart (spooled to disk). Each piece is tested against `parity/oracle/oracle.json`, generated from the real libraries by `parity/oracle/gen_oracle.py` (which also captures the real reset email and a 40-image Pillow corpus). The Google test key/cert in `parity/oracle/*.pem` are for tests only.
- **Tokens and password hashes are shared with Python**, so switching a group on or off never logs anyone out or breaks a password. Access tokens carrying a `purpose` claim (reset link, Calendar OAuth state) are rejected by both engines.
- **Deliberate differences:** Google certs are cached per `Cache-Control: max-age` (Python refetches every login); only RS256 Google tokens; the reset email gets lettre's `Date` header; SMTP addresses must be valid for lettre: with the `admin` group on, the gateway refuses to start if `SMTP_USER` (the sender) is not an email address, and an account whose own email is malformed gets 500 on admin reset; non-PNG/JPEG/WEBP images are recognised by signature only (corrupt GIF/BMP/TIFF give "tidak sesuai" instead of "tidak dapat dibaca"); JSON nested deeper than 900 levels → 400 (Python's limit depends on the stack).
- **Parity:** `make parity-auth` (part of `make parity`) replays ~600 stateful cases against `parity-api` and `parity-gw-native` from identical seeded state (DB, MinIO, Mailhog) and compares responses plus resulting rows/objects/emails after normalising fresh UUIDs, timestamps, tokens and hashes. Each request uses its own client IP via a trusted `X-Forwarded-For`, so rate-limit buckets never leak between tests. Adding an endpoint = route in `kioku_api::routes`, handler, parity cases (valid + malformed corpus).

### Rust API (rewrite Tahap 4: meetings, checkin, action_items)

17 more endpoints in `kioku-api`, same switch: `meetings` = `POST/GET /meetings/`, `GET /meetings/search`, `GET/PATCH/DELETE /meetings/{id}`, `/complete`, `/rsvp`, `/attendance/lock`, `/participants/{pid}/attendance`; `checkin` = `GET /check-in/{token}`, `POST …/confirm`, `PATCH …/action-items/{id}`; `action_items` = `POST /meetings/{id}/action-items`, `PATCH/DELETE /action-items/{id}`, `GET /me/action-items`. Notulen endpoints moved in Tahap 6 (group `notulen`), Calendar OAuth in Tahap 7 (group `calendar`). `/api/v1/meetings` **without** slash (what the frontend calls) is still proxied — FastAPI answers 307 to `/meetings/`, which Rust then serves.
- **Side effects move with the group:** with `meetings` on, the gateway sends the invitation emails (+QR, sync inside the request like Python, failures → `email_logs.status=failed`) **and** does the Google Calendar push sync (`infra/calendar.rs`: refresh token, Fernet with the same `GOOGLE_TOKEN_ENCRYPTION_KEY`, insert/patch/delete events, `invalid_grant` → `connected=false`) in a background task after commit — instead of Celery. So `meetings` needs SMTP (gateway refuses to start if `SMTP_USER` is not an address) and, when `GOOGLE_CALENDAR_SYNC_ENABLED`, the Calendar settings; a sync lost to a gateway restart mid-flight is not retried (Python's Celery task never retried either).
- **Validation:** new body types follow Pydantic lax mode exactly — datetime/date parsing uses the `speedate` crate pinned to pydantic-core's version (0.17.0) with pydantic-core's datetime↔date fallbacks; naive datetimes are stored as UTC. Pinned by `fastapi_validation_t4` in the oracle (real Kioku schemas).
- **Python quirks kept:** unknown `?status=` on the meeting list → 500 (Postgres enum error); search uses ILIKE without escaping; `action_items.source` is written as `manual` explicitly (DB default is `ai`); action-item PATCH applies all permission checks before any DB error (409) can surface; DELETE action item is a bare 204 (no content-type) while DELETE meeting is 204 with `application/json`.
- **Deliberate differences:** participant / action-item order is fixed in Rust (organizer first, then insertion order) where Python's is unspecified; the QR PNG is not byte-identical (same python-qrcode 8.0 segmentation and version, so same pixel size and content; the mask may differ); invitation emails carry lettre's `Date`/`Message-ID`; a participant email that is not a valid address gets `email_logs.status=failed` in Rust (Python depends on the SMTP server).
- **Reminders:** `REMINDER_ENGINE=python|rust` (default `python`) picks who sends the daily action-item reminder at `ACTION_ITEM_REMINDER_HOUR_UTC`:00 UTC. `rust` = `pipeline-worker` (`kioku-pipeline/src/reminders.rs`, independent of `PIPELINE_ENGINE`) and the Celery task no-ops. Items are claimed `FOR UPDATE SKIP LOCKED`; success sets `reminder_sent_at`, failure leaves it for the next day. Apply with `docker compose up -d celery-worker celery-beat pipeline-worker`.
- **Parity:** `make parity-meetings` (part of `make parity`; subset with `PARITY_K=checkin`) — ~80 cases in `parity/meetings` (helpers in `mhelpers.py`, reusing `parity/auth/helpers.py`): responses, rows, new Mailhog messages (incl. QR size) and, for Calendar cases, the requests the mock Google server received plus decrypted credentials. Python's queued Celery tasks are executed in-process like a worker; Rust's background sync is awaited. `test_cross_engine.py` writes with one engine and reads/changes with the other. Reminder logic: `backend/tests/test_reminders.py` and the ignored DB+Mailhog tests in `reminders.rs` (`cargo test -p kioku-pipeline reminders -- --include-ignored --test-threads=1` on the compose network with `TEST_DATABASE_URL` → `meetmate_parity`).

### Rust API (rewrite Tahap 5: recordings)

8 endpoints in `kioku-api` under group `recordings`: `POST/DELETE /meetings/{id}/recording`, `GET …/recording/status`, `GET …/recording/audio`, and the live-recording sessions (`POST …/recording/sessions`, `PUT …/sessions/{sid}/chunks/{index}`, `POST …/sessions/{sid}/finish`, `GET …/sessions/{sid}`). **One switch moves the background work too:** with `recordings` in `GATEWAY_RUST_ROUTES`, `pipeline-worker` finalizes live sessions, runs the sweep and deletes old audio (`kioku-pipeline/src/recordings.rs`), and the Celery sweep no-ops. Apply with `docker compose up -d gateway pipeline-worker celery-worker celery-beat`; flip it while no live session is `finalizing`.
- **Start conditions:** the gateway refuses to start with `recordings` unless `PIPELINE_ENGINE=rust`, `LLM_PROVIDER=gemini` and every `ALLOWED_AUDIO_FORMATS` entry is one of `mp3,mp4,m4a,wav` (an empty entry like `mp3,` also refuses). Rust never enqueues Celery: new recordings are written `queued` and the Rust pipeline worker claims them. The group needs DB + JWT + MinIO.
- **Shared crate `kioku-recording`** (gateway + worker): `probe` (mutagen 1.48.1 port: format scoring, MP3 Xing/VBRI/LAME/CBR estimate, MP4 atoms, WAVE; pinned by the `mutagen` corpus in `parity/oracle/audio/` + `oracle.json`), `storage` (Python's object helpers, each call ensures the bucket), `store::store_recording_result` (exact Python order: 413 size → 413 OpenAI → probe 400s → duration 400 → upload → re-check active pipeline → replace old results in one transaction → 409 on concurrent upload), `session` (chunk keys, `max_chunk_count`).
- **Finalize queue = `recording_sessions` rows in `finalizing`**, leased via `finalize_locked_until` (`RECORDING_FINALIZE_STALE_MINUTES`, heartbeat `PIPELINE_HEARTBEAT_SECONDS`, which must be smaller). Each claim writes a fresh UUID to `finalize_claim`; every write (heartbeat, `failed`, give-back) is fenced on it, so an attempt whose claim was taken over writes nothing — fence on that column, never on the moving `finalize_locked_until`. Success is atomic: `store_recording_result(…, Some(SessionFinalize))` marks the session `finalized` in the same transaction as the new `queued` recording (0 rows → rollback + uploaded object deleted, `StoreError::LeaseLost`), and runs in its own spawned task so SIGTERM/timeout/lost claim can't cut it between commit and cleanup. A session can therefore never produce two recordings. Expired lease = re-claimed, which replaces Python's "requeue stalled finalizing" sweep step (still no attempt cap). One ffmpeg at a time, Python's exact arguments, `PIPELINE_SOFT_TIME_LIMIT_SECONDS` timeout; failure messages are Python's. `finish` clears the lease. SIGTERM releases the lease and claim.
- **Sweep phases are independent:** a failing storage/DB call is logged per session/recording (`SweepStats.errors`) and the rest of the sweep, including audio retention, still runs.
- **Audio retention (new, Rust only):** each sweep deletes the object, then sets `recordings.audio_deleted_at`, for `completed`/`failed` recordings older than `RECORDING_AUDIO_RETENTION_DAYS` (default 30, `0` = never) by `uploaded_at`. Both engines expose the contract: `audio_deleted_at` in `RecordingResponse`, `GET …/audio` → 410 with an explanation, `recording_audio_retention_days` in `GET /config` — which reports the setting only when `recordings` is in `GATEWAY_RUST_ROUTES` and `0` otherwise (nothing deletes audio then; `settings.effective_audio_retention_days`, same rule in the gateway, so `parity-api` sets `GATEWAY_RUST_ROUTES=recordings`). Frontend handoff: `docs/hapus-audio-otomatis-spec-frontend.md`.
- **Deliberate differences:** other formats (FLAC, Ogg, …) are recognised by signature only, so a corrupt one gives "tidak sesuai" where Python says "tidak dapat dibaca"; ID3 frame contents, MP4 metadata and the ID3 extended-header quirk are not parsed; PUT chunk reads at most `RECORDING_CHUNK_MAX_SIZE_MB` + 1 byte and discards the rest; `finish` does not wake the worker (it polls every `PIPELINE_POLL_INTERVAL_SECONDS`).
- **Parity:** `make parity-recordings` (part of `make parity`; subset `PARITY_K=session`) compares ~60 endpoint cases (responses, recording/session rows, MinIO objects) with the Rust recording worker stopped. Background jobs are checked per engine in `parity/tests/test_live_recording.py` (the alternating Python/Rust run of `make parity`; `parity-rust` has `recordings` on and sweeps every minute). DB/MinIO tests: `cargo test -p kioku-pipeline recordings -- --include-ignored --test-threads=1` on the compose network with `TEST_DATABASE_URL` → `meetmate_parity` and the MinIO keys in env.

### Rust API (rewrite Tahap 6: notulen + PDF)

6 endpoints in `kioku-api` under group `notulen`: `PATCH /meetings/{id}/summary`, `PATCH …/transcript/speakers`, `POST …/notulen/publish`, `POST …/notulen/resend`, `GET /meetings/{id}/notulen.pdf`, `GET /check-in/{token}/notulen.pdf` (handlers `handlers/notulen.rs`, `notulen_send.rs`, `checkin::notulen_pdf`). Apply with `docker compose up -d gateway`.
- **Sending moves with the switch:** with `notulen` on, publish/resend no longer queue `send_notulen_task`; the gateway renders the PDF once and emails every participant with an invitation token in a background task after commit (`notulen_send::spawn_send`), then writes all `email_logs` (`distribution`) in one commit — no Celery/Redis, no migration. A send cut off by a gateway restart is lost (Python's task was never retried either). The group needs DB + JWT + SMTP (refuses to start if `SMTP_USER` is not an address) and the DejaVu Serif fonts (`fonts-dejavu-core`/`-extra`, installed in the gateway image) — missing fonts = gateway refuses to start. `ORG_NAME`/`ORG_LOGO_PATH` are read like Python; the logo must be a PNG (`backend/assets/` is copied to `/app/assets` in the gateway image, so `assets/logo.png` means the same file).
- **PDF engine = port of fpdf2 2.8.2** (`kioku-api/src/pdf/`): DejaVu glyph widths (`cw`), `multi_cell` line breaking (WORD mode, default align J = justified lines broken at a space), cursor/margin/page-break rules, header/footer + `{nb}`; written with `pdf-writer` (subset TrueType, `Identity-H` + `ToUnicode`). Parity standard is **same pages and same text per page**, not identical bytes. Width/wrap is pinned by `fpdf_wrap` in `parity/oracle/oracle.json`.
- **WIB fix (both engines):** meeting times in the invitation email, the notulen email and the PDF are now real WIB (UTC+7; naive = UTC) — `services/datefmt.py` / `kioku_common::mail::{to_wib, wib_long}`; email format `05 Desember 2026 21:00 WIB`. Before, UTC was printed with a "WIB" label.
- **Python behaviour kept:** validator messages (`Value error, Ringkasan eksekutif tidak boleh kosong`, `… Nama speaker harus 1-100 karakter`); speaker rename does not touch `notulen_edited_at`, summary edit does (also with body `{}`); version number = `MAX(version)+1` from the DB and a unique violation → 409 `Notulen sedang dikirim, muat ulang halaman`; Message-ID v1 `<notulen-{meeting}-{participant}@{domain}>`, v≥2 replies to it (`In-Reply-To`/`References`), so a resend on the other engine continues the thread; meeting PDF has `content-length` + `filename="notulen-<safe_title>.pdf"` (title outside latin-1 → 500 plain, as Starlette), check-in PDF is streamed (`filename=notulen.pdf`, only the participant's own action items).
- **Deliberate differences:** participant rows in the PDF are ordered organizer first, then insertion order (Python: no ORDER BY); Message-ID v≥2 is `<uuid@domain>` instead of `make_msgid`; a non-ASCII title's attachment filename header is encoded by lettre; logo must be PNG; soft hyphens are not special in line breaking.
- **Parity:** `make parity-notulen` (part of `make parity`; subset `PARITY_K=pdf`) — 23 cases in `parity/notulen` (`nhelpers.py` on top of `parity/meetings/mhelpers.py`): responses, `summaries`/`transcripts`/`notulen_versions`/`email_logs` rows, the notulen emails (headers, Message-ID threading, PDF attachment text per page via `pypdf`) and downloaded PDFs. Python's queued `send_notulen_task` is run in-process; Rust's background send is awaited via `email_logs` (`settle_rust_send` waits for one log row per tokenized recipient, not for a quiet period). PDF participant-table rows are compared as a set (order differs on purpose). `test_cross_engine.py` publishes on one engine and resends on the other.
- **Concurrency (review fix 2026-12-06, both engines):** publish/resend lock the `meetings` row `FOR UPDATE` before checking status and computing `MAX(version)+1`, so a double click gives one 200 and 409s (`Notulen sudah dipublikasikan` / `Tidak ada perubahan sejak versi terakhir`) instead of two published versions and two email batches. The unique `(meeting_id, version)` index stays as a second guard. Tests: `test_concurrent_*` in `backend/tests/test_notulen_publish.py`, `test_concurrent_publish_and_resend` in parity.
- **Known minor, not fixed:** a lone-surrogate speaker label that is not in the transcript gives 400 with U+FFFD in Rust (Python: 500); the PDF `/ToUnicode` map is keyed by glyph, so two code points that share one DejaVu glyph (e.g. U+2000/U+2002) extract as the first one; `parity` `pdf_pages` flattens participant rows across pages.

### Rust API (rewrite Tahap 7: Calendar OAuth)

4 endpoints in `kioku-api` under group `calendar` (handler `handlers/calendar_oauth.rs`): `GET /auth/google/calendar/connect`, `GET /auth/google/calendar/callback`, `GET /me/calendar-status`, `DELETE /auth/google/calendar`. Apply with `docker compose up -d gateway`. With this group every FastAPI endpoint has a Rust twin; only `/docs`, `/redoc`, `/openapi.json` and FastAPI's fallback 404/405/307 stay Python. Python code is **not** removed yet — the switches are the way back.
- **Callback is bound to the browser session (both engines, security fix 2026-12-06):** besides the `state` JWT (`purpose=calendar_connect`, 10 min) the callback now reads the `access_token` cookie and only saves when that user is the state's `sub`; otherwise (no cookie, invalid, other account) → `?calendar=error`, nothing exchanged or stored. Before, a consent URL issued for account A connected whoever completed it to A (OAuth login-CSRF). A user who logs out/switches account between connect and callback has to retry.
- **Contract copied from Python/Starlette:** cookie parsing = Starlette `cookie_parser` + `http.cookies._unquote` (`fastapi/cookies.rs`; first `Cookie` header, last duplicate name wins); `RedirectResponse` = 307, `location` quoted with Starlette's safe set, `content-length: 0`, no content-type; consent URL = `urlencode` (`quote_plus`) in Python's param order; connect with `GOOGLE_CALENDAR_SYNC_ENABLED=false` → 404 before the cookie check; missing cookie → 401 `Belum login` (no `WWW-Authenticate`). Callback failures (bad/expired/wrong-purpose state, Google HTTP ≥ 400, non-JSON, missing `access_token`, bad Fernet key, DB) are logged and redirect to `?calendar=error`; all encryption happens before the DB write, so nothing is half-saved. A missing/falsy `refresh_token` keeps the stored one.
- **Group needs** DB + JWT + `GOOGLE_CLIENT_ID`, `GOOGLE_CLIENT_SECRET`, `GOOGLE_CALENDAR_REDIRECT_URI`, `GOOGLE_TOKEN_ENCRYPTION_KEY`, `GOOGLE_OAUTH_TOKEN_URL`, `CALENDAR_API_TIMEOUT_SECONDS`. The gateway does not refuse to start on an empty/bad Fernet key (same as Python: the callback fails and logs it).
- **Retry settings stay unused:** `CALENDAR_SYNC_MAX_RETRIES` / `CALENDAR_SYNC_RETRY_BACKOFF_*` are read by nobody (Python's tasks never retried; Rust doesn't either) — retrying an event insert after a timeout could duplicate the event. A failed sync is logged and redone on the next meeting edit. `.env.example` and `config.py` now say so.
- **Review 2026-12-06:** security audit found no Critical issue (state/purpose, cookie binding, Fernet, redirect quoting, secret logging all fine). Fixed: doc drift (`GOOGLE_CALENDAR_SYNC_ENABLED=false` only hides `connect`, not status/callback/disconnect), `token_expiry` bounds (1..=9999) in both `calendar_oauth.rs` and `infra/calendar.rs` refresh path (avoiding `Duration::seconds` panic), `state` JWT HMAC verification + raw `Location` comparison in parity, `connect` 404 when sync disabled (pytest + Rust), `Group::Calendar` config/`RouteGroup::Calendar` unit tests, and `Group::Notulen` SMTP requirement unit test. Known minor, not fixed: Rust upsert is SELECT-then-INSERT (two simultaneous first connects → one gets `?calendar=error`, same as Python).
- **Parity:** `make parity-calendar` (part of `make parity`; subset `PARITY_K=callback`) — 18 cases in `parity/calendar` (`chelpers.py` on top of `parity/meetings/mhelpers.py`): responses (verifying `state` JWT HMAC signature and raw `Location` encoding), `connect → callback` round-trip, credentials (tokens decrypted), and the requests the mock Google token endpoint received (`parity/mock_gemini`: code `bad…` → 400, `norefresh…` → no refresh token).
- **Still Python-only, for the "remove Python" stage:** `alembic upgrade head` + `app.services.seed` at backend-api start, FastAPI fallback responses and `/docs`, the parity harness and `ml/evaluation`, and Celery for every switch left on its Python side (`PIPELINE_ENGINE=python`, `REMINDER_ENGINE=python`, groups not in `GATEWAY_RUST_ROUTES`).

### Backend Structure (`backend/app/`)

- `main.py` — FastAPI app, router registration
- `worker.py` — Celery app instance
- `config.py` — `Settings` loaded from the root `.env`; schema + defaults for every setting (see "Configuration" above)
- `database.py` — SQLAlchemy session
- `routers/` — HTTP endpoints (auth, meetings, recordings, checkin)
- `models/` — SQLAlchemy ORM models (map 1:1 to DB tables)
- `schemas/` — Pydantic request/response schemas
- `services/` — Business logic (auth, meeting, storage, email, pipeline)
- `tasks/process_recording.py` — Main Celery task that orchestrates ML calls

### ML Structure (`ml/`)

- `env.py` — `require_env(name)`: reads a setting from the environment, raises a clear error if missing (no defaults here)
- `schemas.py` — Shared Pydantic types: `TranscriptResult`, `SummaryResult`, `ActionItem`, `TranscriptSegment`
- `transcribe.py` — `transcribe(audio_path) -> TranscriptResult`
- `diarize.py` — `diarize(audio_path) -> list[TranscriptSegment]`, `merge_transcript_diarization(...)`
- `extract.py` — `extract_summary(transcript_text) -> SummaryResult`, `extract_action_items(...) -> list[ActionItem]`
- `prompts/` — LLM prompt templates (do not hardcode prompts inline)
- `notebooks/` — Dev experiments only, not imported by backend
- `evaluation/` — Golden dataset + `evaluate.py` for WER/F1 metrics

Backend imports ML directly (not via HTTP):
```python
from ml.transcribe import transcribe
from ml.diarize import diarize, merge_transcript_diarization
from ml.extract import extract_summary, extract_action_items
```

### Frontend Structure (`frontend/`)

- `app/` — Next.js 14 App Router pages
  - `(auth)/` — login, register (no auth required)
  - `meetings/` — dashboard list, create form, detail page
  - `check-in/[token]/` — public check-in page (no auth)
  - `action-items/` — user's own action items
- `components/` — grouped by domain (meetings/, recording/, notulen/)
- `components/ui/` — shadcn auto-generated, do not edit manually
- `lib/api.ts` — axios instance; JWT auto-attached via request interceptor; 401 clears storage + redirects to `/login`
- `lib/utils.ts` — `cn()` (tailwind merge), `isDateOverdue()` (timezone-safe), `extractApiError()` (parses FastAPI `detail` field)
- `types/index.ts` — TypeScript types derived from API contract
- `hooks/` — React Query wrappers: `useRecordingStatus`, `useUploadRecording`, `useDeleteRecording`, `useMyActionItems`, `useUpdateActionItem`

**Frontend state management:** Server state uses `@tanstack/react-query`. Auth token stored in `localStorage` under `access_token` (and mirrored to a cookie so Next.js middleware can read it). User profile cached in `localStorage` under `user_profile` — always parse with `try/catch` since corrupt JSON crashes the main layout.

**React Query cache keys:** `["meeting", id]`, `["recording-status", meetingId]`, `["action-items"]`. When a mutation touches meeting data (e.g. updating an action item), invalidate both `["action-items"]` and `["meeting", meetingId]` — invalidating only one leaves the detail page stale.

**Frontend env var:** Set `NEXT_PUBLIC_API_URL` to override the default API base (`http://localhost:8000/api/v1`).

---

## Key Contracts

### API Base URL
`http://localhost:8000/api/v1`

All endpoints except `/auth/*` and `/check-in/*` require `Authorization: Bearer <jwt_token>`.

Error responses always use: `{ "detail": "message" }`

### ML Function Signatures (frozen — do not change without coordinating with Backend)

```python
def transcribe(audio_path: str) -> TranscriptResult
def diarize(audio_path: str) -> list[TranscriptSegment]
def merge_transcript_diarization(transcript: TranscriptResult, diarization: list[TranscriptSegment]) -> TranscriptResult
def extract_summary(transcript_text: str) -> SummaryResult
def extract_action_items(transcript_text: str, participant_names: list[str]) -> list[ActionItem]
```

All ML functions must raise specific exceptions (not silent fail) and return Pydantic models (not dicts).

### Git Workflow

- Branch naming: `feature/<role>-<name>` (e.g. `feature/backend-upload-endpoint`)
- Never push directly to `main`; PR with at least 1 reviewer
- `main` must always be deployable

---

## Known Schema Gaps

- **`PATCH /action-items/:id`** — `ActionItemUpdateRequest` (`schemas/action_item.py`) **does** include `assignee_participant_id` (added in PR #8). Backend model `ActionItem` assigns via `assignee_participant_id` FK to `meeting_participants.id`, not directly to `users.id`.

(The previous entry here about `PATCH /meetings/:id` not accepting `participant_emails` is no longer accurate — `MeetingUpdate` supports it and `update_meeting()` fully implements add/remove of participants, including sending invitations to newly-added ones.)

---

## Auth Model

JWT + bcrypt, plus optional Google SSO. `User.role` (`user` | `admin` | `superadmin`, default `user`, defined in `backend/app/models/user.py`) is a **global** role stored on the account — separate from per-meeting roles, which are determined by the `MeetingParticipant` relation (organizer vs peserta) and never touch `User.role`.

**Admin & superadmin** (`routers/admin.py`, 10 endpoints): suspend/unsuspend users — enforced on every request via `_decode_user_token`, not just at login, so a suspended user is kicked out immediately rather than merely blocked from re-login. Promote/demote between `user`/`admin`/`superadmin` is guarded so the last active superadmin can't be demoted (the active-superadmin rows are locked `FOR UPDATE` in the same transaction, so two concurrent demotions/suspensions can't both pass — same in Rust). Superadmin-triggered password reset sends an emailed reset link rather than setting the password directly. Opening another user's meeting content requires a fresh justification *every time* it's opened (not granted once and reused); that access, plus every role/suspend change, is written to `AuditLog`, scoped by actor for admins vs. full visibility for superadmins. Admins can soft-delete meetings/recordings, which shows participants a generic deletion notice rather than the content. First superadmin is bootstrapped manually via `scripts/seed_admin.py` (see Development Commands above); every subsequent admin/superadmin is created via promote, not the script.

**Token purpose:** reset-password tokens (`purpose=password_reset`, `PASSWORD_RESET_TOKEN_EXPIRE_MINUTES`) and Calendar OAuth state tokens (`purpose=calendar_connect`) are never accepted as access tokens (`_decode_user_token` rejects any token with a `purpose` claim; fixed 2026-12-03, same in Rust). Reset tokens are single-use: they carry `pwd` = first 16 hex of SHA-256 of the password hash at issue time, and confirm (row locked `FOR UPDATE`) rejects the token once the hash has changed — also when the password was changed some other way in between. Register/login/Google login/verify-email resend are rate-limited at `AUTH_RATE_LIMIT_PER_MINUTE` per IP per endpoint.

**Email verification** (added 2026-12-04, both engines; frontend handoff: `docs/verifikasi-email-spec-frontend.md`). An email address is only trusted after its owner clicks a link sent to it; until then it links to nothing. `users.email_verified_at` is the single gate:
- Register creates the account unverified and emails `{APP_BASE_URL}/verify-email/{token}`. Login with the right password on an unverified account → **403** `"Email belum diverifikasi"`. Re-registering an *unverified* email overwrites name + password (the squatter can't block the real owner); a *verified* email → 400 `"Email sudah terdaftar"`.
- The token is a stateless JWT (`purpose=email_verify`, claims `sub, purpose, email, pwd, exp`, `EMAIL_VERIFICATION_TOKEN_EXPIRE_MINUTES`, default 24 h). `pwd` is the same password fingerprint as reset tokens and is checked on both register and email-change links, so re-registering or a password change/reset kills older links. Confirming an already-verified email again is 200 with no change. `POST /auth/verify-email/resend` always answers 202 (no email enumeration).
- **Confirm needs the account password** (`{token, password}`, review fix 2026-12-05, both engines): clicking only proves the inbox, so otherwise an attacker could register the victim's address with their own password and wait for the victim to click (pre-account hijacking); it also stops mail scanners from activating accounts. Link checks run first (a stale link is always "tidak valid"), the password is checked right before anything is written (`_require_password` / `verify::require_password`, 400 `"Password salah"`), and the endpoint is rate-limited like login. Accounts without a password (Google-only) get 400 on `PATCH /auth/me` with a new email, since they could never confirm the link.
- Changing email via `PATCH /auth/me` does **not** change `email`: it stores `users.pending_email` and mails the link to the new address; confirm moves it over (400 `"Email sudah terdaftar"` if a *verified* account took it meanwhile). Unverified accounts never block a change: whoever clicks the link has proven the inbox, so an unverified row holding that address is deleted at confirm. PATCH with the current email cancels.
- Becoming verified — confirm, Google login, or reset-password confirm — links ownerless `meeting_participants` with that email to the user (`link_participants_by_email` / `verify::link_participants`, guarded by `NOT EXISTS` so nobody gets a second row in a meeting). Invitations only attach to *verified* accounts that don't already have a row in that meeting (`_guest_user_id` / `add_guest`); otherwise the row stays ownerless.
- User-supplied text in email HTML (names, meeting titles, locations, tasks) is escaped with `html.escape` (`_esc` in `services/email.py`, `kioku_common::pycompat::py_html_escape` in Rust); subjects are plain text and not escaped.
- Migration `f8a9b0c1d2e3` marks every pre-existing account verified and runs the same linking once. Seeded admin accounts and `make_user()` in tests are verified by default (`make_user(verified=False)` for the other case).

Magic-link check-in tokens are single-use and do not require login. They intentionally never expire (participants can revisit the check-in portal — notulen, action items — at any time); the check-in *action* itself is separately gated by `attendance_locked` and by the meeting's `scheduled_at + duration_minutes` window.

**Google SSO:** `POST /auth/google` accepts `{ "id_token": "<Google ID token>" }` (verified via `google-auth` against `GOOGLE_CLIENT_ID`, not the authorization-code flow) and returns the same `TokenResponse` shape as `POST /auth/login`. `User.password_hash` is nullable — Google-only accounts have no password. `User.auth_provider` (`"local"` | `"google"`) records how the account was first created; `User.google_sub` is the unique Google account identifier used to look up returning Google users. **Account linking is automatic**: if a Google login's email matches an existing local (password) account, `google_sub` is attached to that same account rather than creating a duplicate — Google always verifies email ownership, so same email is treated as the same person. If that local account was still **unverified**, Google login takes it over: it becomes verified and its password is removed (`password_hash = NULL`), so whoever registered the address without proving it loses access. No domain restriction (`hd` claim) is currently enforced; any Google account can sign in. Toggle the whole feature off via `GOOGLE_SSO_ENABLED=false` in `.env` (endpoint returns 404 when disabled) without a redeploy.

---

## Google Calendar Sync

Push-only sync (Kioku → Google, never the reverse): `create_meeting()`/`update_meeting()`/`delete_meeting()` in `services/meeting.py` enqueue Celery tasks from `tasks/calendar_sync.py` after commit — never called synchronously from the request handler. A failed sync never fails the meeting request; errors are logged and swallowed per-participant so one broken token doesn't block the others. **Whoever owns the `meetings` route group does the sync:** Python/Celery by default, the Rust gateway (`kioku-api/src/infra/calendar.rs`, same rules) when `meetings` is in `GATEWAY_RUST_ROUTES`. The Google endpoints are settings (`GOOGLE_CALENDAR_API_BASE_URL`, `GOOGLE_OAUTH_TOKEN_URL`) only so parity tests can use a mock.

**Fan-out is per-participant, not organizer-only:** every `MeetingParticipant` with a `user_id` who has individually connected their Google account (`GoogleCalendarCredential.connected = true`) gets the event pushed to *their own* calendar. This means one meeting can have N different Google events (one per connected participant), tracked via `CalendarSyncEvent` (unique on `meeting_participant_id`) — there is deliberately no single `google_event_id` column on `meetings`. Removing a participant (via `PATCH /meetings/:id` `participant_emails`) or deleting the meeting snapshots the affected `google_event_id`s **before** the rows cascade away, then deletes those events from Google. In Rust, syncs for the same meeting run one at a time (per-meeting lock) and an event that was created but could not be recorded is deleted again; Celery has no such guard (two quick edits can duplicate an event).

**OAuth flow is authorization-code (not the SSO's ID-token flow)**, since it needs a long-lived `refresh_token`: `GET /auth/google/calendar/connect` → redirects to Google consent (scope `calendar.events`, `access_type=offline`, `prompt=consent` to force a refresh token every time) → `GET /auth/google/calendar/callback` exchanges the code and stores tokens **encrypted at rest** (`services/crypto.py`, Fernet, key in `GOOGLE_TOKEN_ENCRYPTION_KEY`). Both of these two endpoints are reached via full-page browser redirect (`window.location.href`, not axios), so they authenticate off the `access_token` **cookie** (`get_current_user_from_cookie`), not the `Authorization` header — the OAuth `state` param is itself a short-lived signed JWT (`purpose: calendar_connect`, 10 min) carrying the user id; since 2026-12-06 the callback **also** requires the `access_token` cookie of that same user (otherwise `?calendar=error`, nothing stored), so a consent URL issued for one account can't connect someone else's Google calendar to it (OAuth login-CSRF). `GET /me/calendar-status` and `DELETE /auth/google/calendar` are normal Bearer-authenticated JSON endpoints.

Access tokens auto-refresh before each API call (`services/calendar.py::get_valid_access_token`); if the refresh fails with `invalid_grant` (user revoked access from their Google account settings, not via Kioku's Disconnect button), the credential is marked `connected = false` so `/me/calendar-status` reflects reality instead of silently going stale.

Event content is intentionally minimal: title + time + location only — `description`/`agenda_text` are never sent to Google (privacy tradeoff, same reasoning as the transcript/cloud-LLM note above). `attendees` is never populated, so Google never sends its own invite emails on top of Kioku's existing ones.

Toggle the whole feature off via `GOOGLE_CALENDAR_SYNC_ENABLED=false` in `.env` — hides `/auth/google/calendar/connect` and disables the Celery sync tasks (they no-op) without a redeploy.

---

## Storage

- Dev: MinIO (local S3-compatible, docker compose). The official `minio/minio` image was removed from Docker Hub (upstream community edition is archived), so compose uses a community build pinned by digest via `MINIO_IMAGE` (default `netvark/minio@sha256:…`). Keep a local copy with `docker save`; do not switch to `minio/minio` or an unpinned `:latest`.
- Prod target: Cloudflare R2
- Access via `services/storage.py` using boto3 S3 client. Besides file helpers it has `put_bytes`, `get_bytes`, `list_objects(prefix)` and `delete_prefix(prefix)` for live-recording chunks; call them through the module (`storage.put_bytes`) so tests can monkeypatch them.

Audio file limits (defaults; change in `.env` via `ALLOWED_AUDIO_FORMATS`, `MAX_UPLOAD_SIZE_MB`, `MAX_AUDIO_DURATION_HOURS`): mp3/mp4/wav/m4a, max 200MB, max 2 hours.

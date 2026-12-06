# Rust Tahap 8 (Hapus Python & Rapikan Repo) — Implementation Plan

> Eksekusi bertahap di branch `feature/backend-rust-pipeline`. Test hemat & terfokus di tiap langkah; suite lengkap & ukur RAM di akhir. **JANGAN `git push` atau buat PR.**

**Goal:** Seluruh backend, worker, migrasi, auto-seed, `/docs`, evaluasi ML, dan test regresi berjalan murni di Rust tanpa FastAPI, Celery, Beat, maupun Redis, dengan struktur direktori akhir `backend/` yang bersih.

**Spec:** `docs/superpowers/specs/2026-12-06-rust-cleanup-tahap8-design.md`

## Global Constraints

- `frontend/` **tidak boleh disentuh** (`git diff frontend/` wajib kosong).
- Database tes wajib berakhiran `_test` (`meetmate_test`) — dilarang menyentuh DB dev `meetmate`.
- Commit rapi per sub-tahap, mudah di-revert bila diperlukan.

---

### Task 1 (Sub-tahap 8.1): Migrasi SQL (`sqlx`) & Auto-Seeder di Rust

**Files:**
- `backend-rs/migrations/0001_initial_schema.sql`
- `backend-rs/kioku-api/Cargo.toml` (`sqlx` feature `"migrate"`)
- `backend-rs/kioku-api/src/infra/db.rs` (`migrate(&pool)`)
- `backend-rs/kioku-api/src/infra/seed.rs` (port `backend/app/services/seed.py`)
- `backend-rs/kioku-api/src/infra/mod.rs`

**Checklist:**
- [ ] Buat `0001_initial_schema.sql` dari skema Alembic head `b0c1d2e3f4a5` (15 enum, 15 tabel bisnis, PK/UNIQUE/FK, seluruh indeks termasuk partial index `uq_recording_sessions_active_per_meeting`, `DROP TABLE IF EXISTS public.alembic_version`), memakai guard idempoten (`CREATE TYPE` via `DO $$ ... duplicate_object`, `IF NOT EXISTS`).
- [ ] Implementasikan `infra::seed`: baca `SUPERADMIN_*` lalu `ADMIN_*`, `py_strip` + lowercase email, pasangan setengah terisi dilewati dengan pesan ke stderr, akun baru dibuat verified (`auth_provider='local'`, bcrypt cost 12), akun lama tidak pernah ditimpa password/nama/`email_verified_at`, kenaikan role dicatat ke `audit_logs` (`actor_id = NULL`, `promote_user`), tidak pernah demote, dan error tak terduga tidak memblokir startup.
- [ ] Unit test `seed` + test integrasi `#[ignore]` untuk migrasi dari DB kosong & seeder di `meetmate_test`.
- [ ] Commit: `feat(db): add sqlx baseline schema migration and admin auto-seeder in Rust`.

---

### Task 2 (Sub-tahap 8.2): Lebur `kioku-gateway` → `kioku-api`, `/docs`, & Pensiunkan Saklar Transisi

**Files:**
- `backend-rs/assets/openapi.json` (ekspor dari FastAPI `/openapi.json`, selaraskan `/api/v1/meetings`) & `backend-rs/assets/logo.png`
- `backend-rs/Cargo.toml` (hapus member `kioku-gateway`)
- Hapus `backend-rs/kioku-gateway/`
- `backend-rs/kioku-api/Cargo.toml` (tambah `ipnet`, `tracing-subscriber`, features `axum`/`tokio` untuk server HTTP)
- `backend-rs/kioku-api/src/{main.rs, http.rs, cors.rs, client_ip.rs, docs.rs, config.rs, state.rs, routes.rs, lib.rs}`
- `backend-rs/kioku-recording/src/store.rs` (hapus field `llm_provider` & `openai_transcribe_max_upload_mb` dari `StoreLimits`)
- `backend-rs/kioku-pipeline/src/{config.rs, main.rs, recordings.rs, reminders.rs}` (hapus cek `PIPELINE_ENGINE`, `REMINDER_ENGINE`, `GATEWAY_RUST_ROUTES`, `LLM_PROVIDER`, `OPENAI_*`)
- `backend-rs/kioku-common/src/{lib.rs, env_check.rs}` (ganti `oracle::assert_defaults_match` dengan cek konsistensi terhadap `.env.example`)
- `.env.example` (perbarui daftar setting agar sinkron dengan unit test konsistensi setting Rust)

**Checklist:**
- [ ] Ekspor `openapi.json` dari FastAPI sebelum dimatikan, simpan di `backend-rs/assets/openapi.json`, salin `backend/assets/logo.png` ke `backend-rs/assets/logo.png`.
- [ ] Lebur `kioku-gateway` ke `kioku-api`: `main.rs` menjalankan migrasi (`?`), auto-seed (non-fatal), lalu `axum::serve` di `0.0.0.0:8000` dengan `SIGTERM`/`SIGINT`.
- [ ] Layani `/health`, `/api/v1/config` (`recording_audio_retention_days` langsung dari `RECORDING_AUDIO_RETENTION_DAYS`), `/openapi.json`, `/docs`, `/redoc`, serta `/api/v1/meetings` (tanpa `/`) dan `/api/v1/meetings/` (dengan `/`) langsung tanpa redirect 307.
- [ ] Pastikan urutan HTTP sesuai Starlette: CORS preflight global (`OPTIONS` + `Origin` + `Access-Control-Request-Method`) → exact route → `405` + `Allow` (termasuk `HEAD` & `OPTIONS` biasa) → `404`.
- [ ] Ganti `GATEWAY_TRUSTED_PROXIES` → `API_TRUSTED_PROXIES` dan `GATEWAY_DB_MAX_CONNECTIONS` → `API_DB_MAX_CONNECTIONS`; hapus seluruh saklar & variabel Python/Celery/Redis/OpenAI/Calendar-retry mati di kode Rust dan `.env.example`.
- [ ] `cargo test --workspace` hijau.
- [ ] Commit: `feat(api): standalone kioku-api server with /docs and retired transition switches`.

---

### Task 3 (Sub-tahap 8.3): Port `kioku-eval`, Pindahkan Testdata Oracle, `mock_gemini` Rust, & Test Regresi

**Files:**
- `backend-rs/testdata/` (`oracle.json`, `audio/*`, `google_test_cert.pem`, `google_test_key.pem`, `tiny.m4a`)
- `.gitignore` (tambahkan `!backend-rs/testdata/**` dan `!backend/testdata/**` agar file `.pem` khusus test ikut git)
- `backend-rs/kioku-pipeline/src/{lib.rs, eval.rs, bin/kioku-eval.rs}`
- `backend-rs/kioku-api/tests/{common/mod.rs, common/mock_google.rs, http_contract.rs, auth_admin.rs, meetings_calendar.rs, recordings_notulen.rs}`
- Perbarui path oracle di unit test `kioku-common`, `kioku-api`, `kioku-recording`, `kioku-pipeline`, dan guard nama DB `*_parity` → `*_test` di test `#[ignore]` `kioku-pipeline`.

**Checklist:**
- [ ] Salin fixture oracle & audio ke `backend-rs/testdata/` dan perbarui seluruh path di unit test Rust.
- [ ] Buat `kioku-eval` (`compute_wer`, `task_match` threshold 0.4, `compute_action_item_f1`, baca `.env`, proses `sample_02..11`, tulis `results.json`) + unit test metrik WER/F1.
- [ ] Buat server mock in-process (`mock_google.rs` berbasis `axum`) yang meniru Gemini Files/Generate, Google SSO certs, Google OAuth token, dan Google Calendar events.
- [ ] Tambah test integrasi hemat (`#[ignore]`, database `meetmate_test`) untuk kontrak HTTP, auth/verifikasi/admin, meetings/checkin/calendar, serta recordings/pipeline/notulen PDF.
- [ ] Jalankan unit test + seluruh integration test `--ignored` sampai hijau.
- [ ] Commit: `feat(test,eval): port kioku-eval, mock Google/Gemini server, and Rust regression tests`.

---

### Task 4 (Sub-tahap 8.4): Hapus Layanan & Kode Python, Rename `backend-rs/` → `backend/`, Rapikan Repo

**Langkah eksplisit (urutan perintah aman):**
1. Pindahkan prompt & golden dataset ke dalam `backend-rs/`:
   - Salin `ml/prompts/{transcribe.txt,summary.txt,action_items.txt}` → `backend-rs/prompts/`.
   - Salin `ml/evaluation/golden_dataset/sample_01..sample_11/` dan `ml/evaluation/results.json` → `backend-rs/evaluation/` (JANGAN salin `coba.py`, `result 1.json`, `results_gmn.json`, `results_full gmn.json`, maupun `voice1.m4a..voice10.m4a`).
2. Hentikan container Python lama yang sedang jalan agar tidak mengunci bind-mount:
   - `docker compose --profile parity down --remove-orphans` (tanpa `-v` dulu).
3. Hapus kode Python & folder/file sampah:
   - Hapus penuh direktori `backend/` (Python), `ml/`, `parity/`, `backend;C/`, `parity;C/`.
   - Hapus `scripts/start-worker.bat` dan `scripts/start-worker.sh`.
4. Rename `backend-rs/` menjadi `backend/`:
   - `git mv backend-rs backend`
   - Perbarui `backend/Dockerfile`:
     - `WORKDIR /repo/backend`
     - `COPY backend/ /repo/backend/`
     - Build release binary `kioku-api`, `kioku-pipeline`, dan `kioku-eval`.
     - Stage `worker` (`debian:trixie-slim` + `libsndfile1`, `ffmpeg`, `ca-certificates`): `COPY backend/prompts/ /app/prompts/`, `COPY --from=builder /usr/local/bin/kioku-pipeline /usr/local/bin/kioku-eval /usr/local/bin/`, `ENV PROMPTS_DIR=/app/prompts`, `CMD ["kioku-pipeline"]`.
     - Stage `api` (`debian:trixie-slim` + `ca-certificates`, `fonts-dejavu-core`, `fonts-dejavu-extra`): `WORKDIR /app`, `COPY backend/assets/ /app/assets/`, `COPY --from=builder /usr/local/bin/kioku-api /usr/local/bin/kioku-api`, `EXPOSE 8000`, `CMD ["kioku-api"]`.
5. Perbarui `docker-compose.yml`:
   - Hapus `x-parity-api-env`, `gateway`, `backend-api` (Python), `celery-worker`, `celery-beat`, `redis`, `mock-gemini`, `parity-*`, dan volume `redis_data`.
   - Service yang tersisa:
     - `frontend` (`depends_on: [backend-api]`)
     - `backend-api` (`dockerfile: backend/Dockerfile`, `target: api`, `container_name: meetmate_backend_api`, `ports: ["8000:8000"]`, `env_file: [.env]`, `environment`: `DATABASE_URL`, `MINIO_ENDPOINT=minio:9000`, `MINIO_PUBLIC_ENDPOINT=${MINIO_PUBLIC_ENDPOINT:-localhost:9000}`, `SMTP_HOST=${SMTP_HOST_DOCKER:-mailhog}`, `depends_on: postgres: service_healthy`)
     - `pipeline-worker` (`dockerfile: backend/Dockerfile`, `target: worker`, `container_name: meetmate_pipeline_worker`, `env_file: [.env]`, `environment`: `DATABASE_URL`, `MINIO_ENDPOINT=minio:9000`, `SMTP_HOST=${SMTP_HOST_DOCKER:-mailhog}`, `depends_on: postgres: service_healthy`)
     - `postgres`, `minio`, `mailhog`, `adminer`.
6. Rapikan `.gitignore`, `.pre-commit-config.yaml`, dan file untracked `docs/`:
   - `.gitignore`: hapus aturan Python/Celery/parity lama, pastikan ada `target/`, `.superpowers/`, `PANDUAN-EXPO.md`, dan `!backend/testdata/**`.
   - `.pre-commit-config.yaml`: hapus repo `ruff-pre-commit`, sisakan `pre-commit-hooks` (`trailing-whitespace`, `end-of-file-fixer`, `check-yaml`, `check-toml`, `check-added-large-files`).
   - `git add docs/` untuk 9 file dokumentasi untracked (`chatbot-spec-*.md`, `rekam-langsung-spec-*.md`, dan 5 file spec/plan di `docs/superpowers/`).
7. Verifikasi build image `kioku-rs-dev` dari path baru `backend/Dockerfile` + `cargo test --workspace` hijau, lalu commit:
   - `refactor!: remove Python backend/ML/parity and move Rust workspace to backend/`.

---

### Task 5 (Sub-tahap 8.5): Dokumentasi, Makefile Windows-Safe, Uji `down -v`, & Ukur RAM Akhir

**Files:**
- `Makefile` & `scripts/make.bat`
- `README.md`
- `CLAUDE.md`
- `C:\Users\acer\.claude\projects\E--MeetMate-Aplikasi\memory\rust-rewrite-plan.md`

**Checklist:**
- [ ] Tulis ulang `Makefile` (100% kompatibel Windows `cmd` — tanpa `if [ -f ... ]`, tanpa `VAR=x cmd`, tanpa `$(CURDIR)` bermasalah) & `scripts/make.bat` untuk target: `init`, `up`, `build`, `down`, `down-v`, `logs`, `logs-api`, `logs-worker`, `build-api`, `build-worker`, `build-frontend`, `test-unit`, `test`, `eval`, `pre-commit`.
- [ ] Perbarui `README.md` dan `CLAUDE.md` agar menggambarkan arsitektur Rust native penuh (`backend-api`, `pipeline-worker`, `kioku-eval`, `backend/migrations/`, `seed.rs`, tanpa FastAPI/Celery/Redis/Alembic).
- [ ] Pastikan `git diff frontend/` kosong.
- [ ] Uji penuh dari nol: `docker compose down -v` lalu `docker compose up -d --build`. Cek log `meetmate_backend_api` (migrasi + auto-seed sukses), cek `/health`, `/api/v1/config`, `/docs`, `/openapi.json`, login akun seed + `GET /api/v1/meetings` (200 langsung), `405` + `Allow`, `404`, dan CORS preflight.
- [ ] Jalankan `make test` (unit + integration suite di `meetmate_test`) dan pastikan hijau.
- [ ] Ukur `docker stats --no-stream` seluruh container aktif, catat hasilnya di `rust-rewrite-plan.md`.
- [ ] Commit: `docs: update Makefile, README, and CLAUDE.md for pure-Rust backend`.

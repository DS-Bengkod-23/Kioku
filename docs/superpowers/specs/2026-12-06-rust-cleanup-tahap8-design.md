# Rust Rewrite Tahap 8 — Hapus Python Sepenuhnya & Rapikan Struktur Repo (Desain)

Tanggal: 2026-12-06
Branch: `feature/backend-rust-pipeline`

## Tujuan

Menyelesaikan tahap penutup rewrite backend Kioku:
1. Memensiunkan seluruh kode dan container Python (`FastAPI`, `Alembic`, `Celery`, `Celery Beat`, `Redis`, `ml/`, `parity/`).
2. Menjadikan backend Rust berdiri sendiri penuh: migrasi skema Postgres saat startup (`sqlx`), auto-seeder akun `SUPERADMIN_*`/`ADMIN_*`, rute fallback HTTP (`404`, `405` + `Allow`, `HEAD`, CORS preflight global, `/api/v1/meetings` tanpa slash), halaman dokumentasi `/docs` + `/redoc` + `/openapi.json`, evaluasi kualitas ML (`kioku-eval`), serta suite test regresi Rust mandiri.
3. Menata ulang struktur direktori repo (`backend-rs/` → `backend/`) dan membersihkan file/folder sisa transisi tanpa menyentuh `frontend/`.

## Keputusan Desain (Disepakati bersama User)

1. **Peleburan Crate & Nama Service Akhir:**
   - Crate `kioku-gateway` dilebur ke dalam `kioku-api` (menjadi binary + library crate). Workspace Rust di `backend/Cargo.toml` memiliki 4 crate: `kioku-common`, `kioku-recording`, `kioku-api`, `kioku-pipeline`.
   - Direktori `backend-rs/` di-rename menjadi `backend/` setelah `backend/` Python dihapus.
   - Di `docker-compose.yml`, service API bernama **`backend-api`** (`meetmate_backend_api`, port `8000:8000`) dan worker bernama **`pipeline-worker`** (`meetmate_pipeline_worker`).
2. **Kontrak HTTP Mandiri & `/docs`:**
   - `GET /api/v1/meetings` dan `POST /api/v1/meetings` (tanpa `/`) maupun `/api/v1/meetings/` (dengan `/`) dilayani langsung oleh handler `MeetingList` / `MeetingCreate` tanpa redirect `307`.
   - `GET /openapi.json`, `GET /docs` (Swagger UI), dan `GET /redoc` dipertahankan langsung di `kioku-api` memakai skema OpenAPI aplikasi (`assets/openapi.json`).
   - Preflight CORS (`OPTIONS` + `Origin` + `Access-Control-Request-Method`) dijawab secara global untuk path apa pun seperti `CORSMiddleware` Starlette.
   - Path terdaftar dengan metode tidak cocok (termasuk `HEAD` dan `OPTIONS` tanpa `Origin`) menjawab `405 Method Not Allowed` + header `Allow` + body `{"detail":"Method Not Allowed"}`. Path lain menjawab `404 Not Found` + body `{"detail":"Not Found"}`.
3. **Pembersihan Konfigurasi `.env`:**
   - Dihapus: `GATEWAY_RUST_ROUTES`, `GATEWAY_UPSTREAM_URL`, `GATEWAY_UPSTREAM_CONNECT_TIMEOUT_SECONDS`, `GATEWAY_UPSTREAM_POOL_IDLE_SECONDS`, `GATEWAY_PUBLISH`, `API_PUBLISH`, `PIPELINE_ENGINE`, `REMINDER_ENGINE`, `REDIS_URL`, `REDIS_PASSWORD`, `CELERY_WORKER_CONCURRENCY`, `PIPELINE_TIME_LIMIT_SECONDS`, `CALENDAR_SYNC_MAX_RETRIES`, `CALENDAR_SYNC_RETRY_BACKOFF_SECONDS`, `CALENDAR_SYNC_RETRY_BACKOFF_MAX_SECONDS`, `LLM_PROVIDER`, `OPENAI_API_KEY`, `OPENAI_TRANSCRIBE_MODEL`, `OPENAI_MODEL`, `OPENAI_TRANSCRIBE_MAX_UPLOAD_MB`, `INSTALL_LOCAL_DIARIZATION`, `HF_TOKEN`, `BACKEND_BASE_URL`.
   - Diganti namanya: `GATEWAY_TRUSTED_PROXIES` → `API_TRUSTED_PROXIES`, `GATEWAY_DB_MAX_CONNECTIONS` → `API_DB_MAX_CONNECTIONS`.
   - `GET /api/v1/config` selalu melaporkan `recording_audio_retention_days` langsung dari `RECORDING_AUDIO_RETENTION_DAYS` (default `30`, `0` = tidak pernah).
   - Konsistensi variabel setting Rust terhadap `.env.example` dijaga oleh unit test Rust (menggantikan `test_env_example.py` dan `oracle::assert_defaults_match`).
4. **Migrasi DB & Auto-Seeder:**
   - `backend/migrations/0001_initial_schema.sql` memuat baseline skema penuh (15 enum, 15 tabel bisnis, seluruh constraint & indeks termasuk partial unique index `uq_recording_sessions_active_per_meeting`) dengan guard idempoten agar aman dijalankan pada DB kosong (`down -v`, `meetmate_test`) maupun DB lokal eksisting.
   - `kioku_api::infra::seed` mem-port seluruh aturan idempoten `seed.py` (`SUPERADMIN_*` lebih dulu dari `ADMIN_*`, password & nama tidak pernah ditimpa, akun belum terverifikasi tetap belum terverifikasi, kenaikan role dicatat ke `audit_logs` dengan `actor_id = NULL`, tidak pernah demote, error seeder dicatat ke stderr tanpa menghentikan startup API).
5. **Evaluasi ML (`kioku-eval`) & Pengujian Regresi:**
   - Binary `kioku-eval` di `kioku-pipeline` menghitung WER & Action Item F1 (`sample_02..sample_11`) memakai klien Gemini & prompt produksi.
   - `backend/evaluation/` hanya menyimpan `golden_dataset/sample_01..11/` dan `results.json`; file eksperimen lepas (`coba.py`, `result 1.json`, `results_*gmn.json`, `voice1..10.m4a`) dihapus.
   - Fixture oracle (`oracle.json`, korpus audio mutagen, sertifikat uji Google, `tiny.m4a`) disimpan di `backend/testdata/`.
   - Server tiruan Gemini + Google OAuth/Certs/Calendar ditulis ulang dalam Rust (`axum` in-process) untuk suite test integrasi `kioku-api` terhadap database `meetmate_test`.
6. **Kebersihan Repo:**
   - 9 file dokumentasi untracked di `docs/` di-commit.
   - `.superpowers/` dan `PANDUAN-EXPO.md` ditambahkan ke `.gitignore` (file lokal tidak dihapus).
   - Folder/file nyasar (`backend;C/`, `parity;C/`, `backend/.env`, `backend/.env.example`) dihapus.
   - `frontend/` tidak disentuh (`git diff frontend/` kosong).

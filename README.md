# Kioku

<p align="center">
  <img src="assets/LogoApp.png" alt="Kioku Logo" width="150">
</p>

> Your meeting companion. Auto-transcribe, summarize, and distribute notulen — self-hosted infrastructure, cloud Gemini LLM for transcription/summarization.

Kioku adalah aplikasi manajemen rapat *end-to-end* untuk rapat luring (rapat kantor, FGD, interview): penjadwalan, undangan email + QR check-in, presensi mandiri/manual, rekam langsung di browser atau unggah audio, transkripsi & ringkasan otomatis via Gemini, hingga distribusi notulen PDF via email.

Seluruh infrastruktur (database, object storage, email) berjalan *self-hosted* via Docker Compose dengan backend murni **Rust** (`axum`, `sqlx`, `tokio`).

---

## Features

- Buat rapat dengan jadwal, lokasi terstruktur, agenda, daftar peserta, dan sinkronisasi opsional ke Google Calendar
- Kirim undangan email beserta magic-link & QR check-in (peserta tidak wajib login)
- Presensi mandiri via link maupun manual oleh organizer
- Unggah audio (`mp3`, `mp4`, `wav`, `m4a`, maks 2 jam) atau rekam langsung di browser (potongan digabung otomatis oleh worker)
- Transkripsi otomatis Bahasa Indonesia + label speaker + ringkasan + ekstraksi action item via Gemini API
- Review/edit notulen, rename speaker, publikasi versi, dan distribusi PDF notulen via email ber-thread
- Hapus audio otomatis berdasarkan retensi (`RECORDING_AUDIO_RETENTION_DAYS`), transkrip & notulen tetap tersimpan
- Role `user`, `admin`, `superadmin` dengan Google SSO, verifikasi email, dan audit log

---

## Tech Stack

| Layer | Tech |
|---|---|
| Frontend | Next.js 14, shadcn/ui, Tailwind CSS |
| Backend API | Rust (`kioku-api` — `axum`, `sqlx`, `lettre`, `pdf-writer`) |
| Background Worker | Rust (`kioku-pipeline` — `tokio`, `ffmpeg`, `libsndfile`, Gemini REST API) |
| Database | PostgreSQL 16 (migrasi otomatis `sqlx`) |
| Storage | MinIO (dev) / Cloudflare R2 (prod, S3-compatible) |
| Email | Mailhog (dev) / SMTP TLS (prod) |
| Infra | Docker Compose |

---

## Architecture

```mermaid
flowchart TD
    User(["User / Browser"])

    subgraph Frontend["Frontend — Next.js :3000"]
        UI["App Router & React Query"]
    end

    subgraph Backend["Backend Rust (backend/)"]
        API["backend-api (kioku-api :8000)\nMigrations + Auto-Seed + REST API + /docs"]
        Worker["pipeline-worker (kioku-pipeline)\nGemini Pipeline + Live Finalize/Sweep + Retention + Daily Reminders"]
    end

    subgraph Infra["Infrastruktur Self-Hosted"]
        PG[("PostgreSQL\n:5432")]
        MinIO[("MinIO / R2\n:9000")]
        Mail["Mailhog / SMTP\n:1025"]
    end

    Cloud["Google Cloud APIs\n(Gemini, OAuth/SSO, Calendar)"]

    User -->|HTTP| Frontend
    Frontend -->|REST API| API
    API -->|SQLx| PG
    API -->|S3| MinIO
    API -->|SMTP| Mail
    API -->|HTTPS| Cloud
    Worker -->|FOR UPDATE SKIP LOCKED| PG
    Worker -->|S3 + ffmpeg| MinIO
    Worker -->|SMTP| Mail
    Worker -->|Gemini Files & Generate| Cloud
```

---

## Backend Benchmark (Python → Rust)

Backend Kioku ditulis ulang dari stack Python (`FastAPI`, `Celery Worker/Beat`, `Redis`, `Alembic`) ke Rust murni (`kioku-api` & `kioku-pipeline`), menekan konsumsi memori, ukuran image Docker, serta kompleksitas layanan:

| Metrik | Sebelum (Python Stack) | Sesudah (Pure Rust) |
|---|---|---|
| RAM `backend-api` (idle) | `108 MB` (`FastAPI`) | `8.406 MiB` |
| RAM `pipeline-worker` (idle / pasca-rekaman) | `753 MB` (anak `60 MB` → `143 MB`) | `8.801 MiB` / `48,6 MB` |
| Total RAM stack Kioku (idle, seluruh container) | `≈1,4 GB` | `≈ 241 MiB` (pengukuran awal pure Rust) |
| Ukuran image `backend-api` | `1GB` | `184MB` |
| Ukuran image `worker` | `1.83GB` per image (Worker & Beat) | `785MB` (termasuk `ffmpeg` & `libsndfile1`) |

**Layanan yang dipensiunkan:** `FastAPI`, `Celery Worker`, `Celery Beat`, `Redis`, dan `Alembic` — antrean job kini ditangani PostgreSQL (`FOR UPDATE SKIP LOCKED`) dan migrasi dijalankan otomatis oleh `sqlx`.

---

## Prerequisites

- [Docker + Docker Compose](https://docs.docker.com/get-docker/)
- **Gemini API Key** dari Google AI Studio (`GEMINI_API_KEY`)

---

## Quick Start

Seluruh service berjalan di Docker — tidak perlu menginstal Rust ataupun Node.js secara lokal.

```bash
git clone <repo-url>
cd Aplikasi
make init              # menyalin .env.example ke .env (tidak menimpa jika sudah ada)
```

Isi `GEMINI_API_KEY` dan `JWT_SECRET_KEY` di `.env`, lalu atur akun admin pertama (opsional tapi disarankan):

```env
SUPERADMIN_EMAIL=super@kioku.test
SUPERADMIN_PASSWORD=ganti-password-ini
ADMIN_EMAIL=admin@kioku.test
ADMIN_PASSWORD=ganti-password-ini
```

Lalu bangun dan jalankan seluruh container:

```bash
make build
```

Migrasi database (`backend/migrations/`) dan auto-seeder akun admin berjalan otomatis setiap `backend-api` start.

| Service | URL |
|---|---|
| Aplikasi (Frontend) | http://localhost:3000 |
| Backend API Docs (Swagger UI) | http://localhost:8000/docs |
| Backend API ReDoc | http://localhost:8000/redoc |
| Mailhog (Email Preview) | http://localhost:8025 |
| MinIO Console | http://localhost:9001 |
| Adminer (DB Viewer) | http://localhost:8080 |

---

## Useful Commands

```bash
make up             # nyalakan semua container
make down           # hentikan semua container
make down-v         # hentikan container & hapus volume (reset DB total)
make logs           # lihat semua log
make logs-api       # log backend-api
make logs-worker    # log pipeline-worker
make build-api      # rebuild & restart backend-api saja
make build-worker   # rebuild & restart pipeline-worker saja
make build-frontend # rebuild & restart frontend saja
make test-unit      # jalankan unit test Rust (cepat, tanpa DB)
make test           # jalankan unit test + integration test terhadap meetmate_test
make eval           # jalankan evaluasi WER & Action Item F1 (kioku-eval)
```

---

## Project Structure

```text
Aplikasi/
├── assets/
│   └── LogoApp.png             # Logo untuk README
├── backend/                    # Rust workspace
│   ├── Cargo.toml
│   ├── Dockerfile              # Target: dev, api, worker
│   ├── migrations/             # Baseline SQL migrations (sqlx)
│   ├── prompts/                # Template prompt Gemini
│   ├── assets/                 # logo.png & openapi.json
│   ├── evaluation/             # Golden dataset & results.json
│   ├── testdata/               # Oracle fixtures & audio corpus
│   ├── kioku-common/           # Shared helpers, env, mail, S3
│   ├── kioku-recording/        # Audio probe, S3 storage, session finalize store
│   ├── kioku-api/              # HTTP server (:8000), REST endpoints, PDF, seed, tests
│   └── kioku-pipeline/         # Background worker & kioku-eval CLI
├── frontend/                   # Next.js 14 App Router
├── docs/                       # Dokumentasi, kontrak API, & desain
├── scripts/
│   └── make.bat                # Shortcut Windows tanpa GNU make
├── docker-compose.yml
├── .env.example
└── Makefile
```

---

## License

[MIT](LICENSE)

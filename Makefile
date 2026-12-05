.PHONY: init up down logs migrate restart build check pre-commit infra build-worker build-api build-frontend test parity rs-test parity-gateway parity-auth parity-meetings parity-recordings parity-notulen parity-calendar

# Setup awal — bikin .env dari .env.example kalau belum ada (tidak menimpa yang sudah ada)
init:
	@if [ -f .env ]; then \
		echo ".env sudah ada, tidak ditimpa."; \
	else \
		cp .env.example .env; \
		echo ".env dibuat dari .env.example — isi GEMINI_API_KEY dulu sebelum 'make up'."; \
	fi

# Menjalankan semua services
up:
	docker compose up -d

# Membangun ulang dan menjalankan semua services
build:
	docker compose up --build -d
	docker image prune -f

# Menghentikan semua services
down:
	docker compose down

# Menghentikan semua services dan menghapus volume (reset database)
down-v:
	docker compose down -v

# Melihat logs dari semua services
logs:
	docker compose logs -f

# Melihat logs khusus backend API
logs-api:
	docker compose logs -f backend-api

# Melihat logs khusus celery worker
logs-worker:
	docker compose logs -f celery-worker

# Melihat logs khusus celery beat (scheduler reminder harian)
logs-beat:
	docker compose logs -f celery-beat

# Menjalankan migrasi database di dalam container backend
migrate:
	docker compose exec backend-api alembic upgrade head

# Menjalankan format pre-commit secara manual
pre-commit:
	pre-commit run --all-files

# Menjalankan test suite backend (pytest di dalam container backend-api)
test:
	docker compose exec backend-api python -m pytest

# Test paritas pipeline rekaman (rewrite Rust): Gemini tiruan + database meetmate_parity.
# Skenario yang sama dijalankan ke engine Python, lalu ke worker Rust (bergantian,
# supaya worker Rust tidak ikut mengambil rekaman milik run Python).
parity:
	docker compose --profile parity up -d --build mock-gemini
	docker compose --profile parity stop parity-rust
	PARITY_ENGINES=python docker compose --profile parity run --rm --build parity-tests
	docker compose --profile parity up -d --build parity-rust
	PARITY_ENGINES=rust docker compose --profile parity run --rm parity-tests
	docker compose --profile parity stop parity-rust
	$(MAKE) parity-gateway
	$(MAKE) parity-auth
	$(MAKE) parity-meetings
	$(MAKE) parity-recordings
	$(MAKE) parity-notulen
	$(MAKE) parity-calendar

# Test paritas gateway Rust (rewrite Tahap 2): request yang sama ke FastAPI langsung,
# gateway mode proxy, dan gateway mode rute native; hasilnya harus identik.
parity-gateway:
	docker compose --profile parity run --rm --build parity-tests python /app/parity/ensure_db.py
	docker compose --profile parity up -d --build parity-api parity-gw-proxy parity-gw-native
	docker compose --profile parity run --rm parity-tests python -m pytest -p no:cacheprovider /app/parity/gateway
	docker compose --profile parity stop parity-api parity-gw-proxy parity-gw-native

# Test paritas auth/profil/admin (rewrite Tahap 3): skenario berstatus (DB, MinIO, Mailhog)
# dijalankan ke FastAPI langsung lalu ke gateway dengan kelompok rute Rust; hasil dinormalisasi
# (UUID baru, waktu, token) lalu harus identik.
parity-auth:
	docker compose --profile parity run --rm --build parity-tests python /app/parity/ensure_db.py
	docker compose --profile parity up -d --build mock-gemini parity-api parity-gw-native
	docker compose --profile parity run --rm parity-tests python -m pytest -p no:cacheprovider /app/parity/auth
	docker compose --profile parity stop parity-api parity-gw-native

# Test paritas meeting/check-in/action item (rewrite Tahap 4). Subset saat iterasi:
#   make parity-meetings PARITY_K=checkin
parity-meetings:
	docker compose --profile parity run --rm --build parity-tests python /app/parity/ensure_db.py
	docker compose --profile parity up -d --build mock-gemini parity-api parity-gw-native
	docker compose --profile parity run --rm parity-tests python -m pytest -p no:cacheprovider /app/parity/meetings $(if $(PARITY_K),-k "$(PARITY_K)")
	docker compose --profile parity stop parity-api parity-gw-native

# Test paritas endpoint rekaman + sesi rekam langsung (rewrite Tahap 5). Worker rekaman Rust
# (parity-rust) dimatikan supaya tidak ikut memfinalisasi sesi milik run FastAPI. Subset:
#   make parity-recordings PARITY_K=session
parity-recordings:
	docker compose --profile parity stop parity-rust
	docker compose --profile parity run --rm --build parity-tests python /app/parity/ensure_db.py
	docker compose --profile parity up -d --build mock-gemini parity-api parity-gw-native
	docker compose --profile parity run --rm parity-tests python -m pytest -p no:cacheprovider /app/parity/recordings $(if $(PARITY_K),-k "$(PARITY_K)")
	docker compose --profile parity stop parity-api parity-gw-native

# Test unit + integrasi crate Rust (backend-rs/) di image dev. Cache cargo disimpan
# di volume Docker supaya build berikutnya cepat.
rs-test:
	docker build --target dev -t kioku-rs-dev -f backend-rs/Dockerfile .
	MSYS_NO_PATHCONV=1 docker run --rm -v "$(CURDIR)":/repo -v kioku-cargo-registry:/usr/local/cargo/registry -v kioku-cargo-target:/repo/backend-rs/target -w /repo/backend-rs kioku-rs-dev cargo test --workspace

# [Hybrid mode] Jalankan infrastruktur + celery-worker sekaligus
infra:
	docker compose up -d postgres redis minio mailhog
	docker compose up --build -d --no-deps celery-worker

# [Hybrid mode] Rebuild celery-worker saja (jika ada perubahan di ml/ atau requirements.txt)
build-worker:
	docker compose build celery-worker
	docker compose up -d --no-deps celery-worker

# Rebuild backend-api saja (jika ada perubahan di backend/ yang dipakai FastAPI, bukan celery-worker)
build-api:
	docker compose up -d --build --no-deps backend-api

# Rebuild frontend saja (jika ada perubahan di frontend/)
build-frontend:
	docker compose up -d --build --no-deps frontend

# Test paritas kelompok notulen (rewrite Tahap 6): edit ringkasan, ganti nama speaker,
# publish/kirim ulang (email + PDF di latar), unduh PDF. PDF dibandingkan per teks halaman.
#   make parity-notulen PARITY_K=summary
parity-notulen:
	docker compose --profile parity run --rm --build parity-tests python /app/parity/ensure_db.py
	docker compose --profile parity up -d --build mock-gemini parity-api parity-gw-native
	docker compose --profile parity run --rm parity-tests python -m pytest -p no:cacheprovider /app/parity/notulen $(if $(PARITY_K),-k "$(PARITY_K)")
	docker compose --profile parity stop parity-api parity-gw-native

# Test paritas kelompok calendar (rewrite Tahap 7): OAuth connect/callback (cookie + state, tukar
# kode ke Google tiruan, kredensial terenkripsi), status, putus.
#   make parity-calendar PARITY_K=callback
parity-calendar:
	docker compose --profile parity run --rm --build parity-tests python /app/parity/ensure_db.py
	docker compose --profile parity up -d --build mock-gemini parity-api parity-gw-native
	docker compose --profile parity run --rm parity-tests python -m pytest -p no:cacheprovider /app/parity/calendar $(if $(PARITY_K),-k "$(PARITY_K)")
	docker compose --profile parity stop parity-api parity-gw-native

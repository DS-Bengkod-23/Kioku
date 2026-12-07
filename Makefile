.PHONY: init up build down down-v logs logs-api logs-worker build-api build-worker build-frontend test-unit test eval pre-commit

# Setup awal — salin .env.example ke .env kalau belum ada (kompatibel Windows cmd)
init:
	@if exist .env (echo .env sudah ada, tidak ditimpa.) else (copy .env.example .env >nul && echo .env dibuat dari .env.example -- isi GEMINI_API_KEY dulu sebelum 'make up'.)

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

# Melihat logs
logs:
	docker compose logs -f

logs-api:
	docker compose logs -f backend-api

logs-worker:
	docker compose logs -f pipeline-worker

# Rebuild per service
build-api:
	docker compose build backend-api
	docker compose up -d --no-deps backend-api

build-worker:
	docker compose build pipeline-worker
	docker compose up -d --no-deps pipeline-worker

build-frontend:
	docker compose build frontend
	docker compose up -d --no-deps frontend

# Unit test Rust (cepat, tanpa database)
test-unit:
	docker build --target dev -t kioku-rs-dev -f backend/Dockerfile .
	docker run --rm -v "%cd%:/repo" -v kioku-cargo-registry:/usr/local/cargo/registry -v kioku-cargo-target:/repo/backend/target -w /repo/backend kioku-rs-dev cargo test --offline --workspace

# Unit test + integration test terhadap database meetmate_test, MinIO, dan Mailhog
test:
	docker compose up -d postgres minio mailhog
	docker build --target dev -t kioku-rs-dev -f backend/Dockerfile .
	docker run --rm --network aplikasi_default -v "%cd%:/repo" -v kioku-cargo-registry:/usr/local/cargo/registry -v kioku-cargo-target:/repo/backend/target -w /repo/backend -e TEST_DATABASE_URL=postgresql://meetmate:meetmate@postgres:5432/meetmate_test -e MINIO_ENDPOINT=minio:9000 -e MINIO_ACCESS_KEY=minioadmin -e MINIO_SECRET_KEY=minioadmin -e SMTP_HOST=mailhog -e SMTP_PORT=1025 kioku-rs-dev sh -c "cargo test --offline --workspace && cargo test --offline --workspace -- --ignored --test-threads=1"

# Evaluasi kualitas ML (WER & Action Item F1) memakai golden_dataset
eval:
	docker compose build pipeline-worker
	docker compose run --rm -v "%cd%/backend/evaluation:/app/evaluation" pipeline-worker kioku-eval

# Menjalankan pre-commit hooks
pre-commit:
	pre-commit run --all-files

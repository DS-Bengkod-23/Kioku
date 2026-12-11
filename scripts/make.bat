@echo off
cd /d "%~dp0.."

if "%1" == "init" (
    if exist .env (
        echo .env sudah ada, tidak ditimpa.
    ) else (
        copy .env.example .env >nul
        echo .env dibuat dari .env.example -- isi GEMINI_API_KEY dulu sebelum up.
    )
    goto :EOF
)

if "%1" == "up" (
    docker compose up -d
    goto :EOF
)

if "%1" == "build" (
    docker compose up --build -d
    docker image prune -f
    goto :EOF
)

if "%1" == "down" (
    docker compose down
    goto :EOF
)

if "%1" == "down-v" (
    docker compose down -v
    goto :EOF
)

if "%1" == "logs" (
    docker compose logs -f
    goto :EOF
)

if "%1" == "logs-api" (
    docker compose logs -f backend-api
    goto :EOF
)

if "%1" == "logs-worker" (
    docker compose logs -f pipeline-worker
    goto :EOF
)

if "%1" == "build-api" (
    docker compose build backend-api
    docker compose up -d --no-deps backend-api
    goto :EOF
)

if "%1" == "build-worker" (
    docker compose build pipeline-worker
    docker compose up -d --no-deps pipeline-worker
    goto :EOF
)

if "%1" == "build-frontend" (
    docker compose build frontend
    docker compose up -d --no-deps frontend
    goto :EOF
)

if "%1" == "test-unit" (
    docker build --target dev -t kioku-rs-dev -f backend/Dockerfile .
    docker run --rm -v "%cd%:/repo" -v kioku-cargo-registry:/usr/local/cargo/registry -v kioku-cargo-target:/repo/backend/target -w /repo/backend kioku-rs-dev cargo test --offline --workspace
    goto :EOF
)

if "%1" == "test" (
    docker compose up -d postgres minio mailhog
    docker build --target dev -t kioku-rs-dev -f backend/Dockerfile .
    docker run --rm --network aplikasi_default -v "%cd%:/repo" -v kioku-cargo-registry:/usr/local/cargo/registry -v kioku-cargo-target:/repo/backend/target -w /repo/backend -e TEST_DATABASE_URL=postgresql://meetmate:meetmate@postgres:5432/meetmate_test -e MINIO_ENDPOINT=minio:9000 -e MINIO_ACCESS_KEY=minioadmin -e MINIO_SECRET_KEY=minioadmin -e SMTP_HOST=mailhog -e SMTP_PORT=1025 kioku-rs-dev sh -c "cargo test --offline --workspace && cargo test --offline --workspace -- --ignored --test-threads=1"
    goto :EOF
)

if "%1" == "eval" (
    docker compose build pipeline-worker
    docker compose run --rm -v "%cd%/backend/evaluation:/app/evaluation" pipeline-worker kioku-eval
    goto :EOF
)

if "%1" == "pre-commit" (
    pre-commit run --all-files
    goto :EOF
)

echo Usage: make [init^|up^|build^|down^|down-v^|logs^|logs-api^|logs-worker^|build-api^|build-worker^|build-frontend^|test-unit^|test^|eval^|pre-commit]

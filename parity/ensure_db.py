"""Siapkan database `*_parity` (buat kalau belum ada + migrasi ke head) dan bucket MinIO-nya.

Dipakai conftest paritas pipeline dan gateway, dan dijalankan sebagai skrip oleh
`make parity-gateway` sebelum `parity-api` dinyalakan (uvicorn butuh skema terbaru).
Menolak jalan di database selain `*_parity`, supaya database dev tidak pernah tersentuh.
"""
import psycopg
from alembic import command
from alembic.config import Config

from app.config import settings
from app.services.storage import get_minio_client


def _plain_url(url: str) -> str:
    return url.replace("postgresql+psycopg://", "postgresql://")


def ensure_parity_db() -> None:
    assert settings.DATABASE_URL.rsplit("/", 1)[-1].endswith("_parity"), (
        "Test paritas hanya boleh jalan di database *_parity, bukan database dev"
    )
    base, db_name = _plain_url(settings.DATABASE_URL).rsplit("/", 1)
    with psycopg.connect(f"{base}/postgres", autocommit=True) as conn:
        exists = conn.execute("SELECT 1 FROM pg_database WHERE datname = %s", (db_name,)).fetchone()
        if not exists:
            conn.execute(f'CREATE DATABASE "{db_name}"')
    command.upgrade(Config("/app/backend/alembic.ini"), "head")

    s3 = get_minio_client()
    existing = {b["Name"] for b in s3.list_buckets().get("Buckets", [])}
    if settings.MINIO_BUCKET not in existing:
        s3.create_bucket(Bucket=settings.MINIO_BUCKET)


if __name__ == "__main__":
    ensure_parity_db()
    print("database & bucket paritas siap")

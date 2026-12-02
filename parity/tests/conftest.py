"""Harness test paritas pipeline rekaman: skenario yang sama untuk engine Python dan Rust.

Dijalankan di service compose `parity-tests` (profile "parity") yang memakai image
celery-worker (punya backend/ dan ml/). DATABASE_URL di service itu menunjuk ke
database terpisah `meetmate_parity`, MinIO memakai bucket terpisah, dan Gemini
diarahkan ke server tiruan `mock-gemini`. Database dev tidak pernah disentuh.

PARITY_ENGINES="python" (default) atau "python,rust" (setelah worker Rust ada).
"""
import io
import os
import time
import uuid
import wave
from datetime import datetime, timedelta, timezone

import httpx
import psycopg
import pytest
from alembic import command
from alembic.config import Config
from sqlalchemy import text

from app.config import settings
from app.database import SessionLocal, engine as sa_engine
from app.models.meeting import Meeting
from app.models.participant import MeetingParticipant, ParticipantRole
from app.models.recording import ProcessingStatus, Recording
from app.models.user import User
from app.services.storage import get_minio_client

MOCK_URL = os.environ.get("PARITY_MOCK_URL", "http://mock-gemini:8090")
ENGINES = [e.strip() for e in os.environ.get("PARITY_ENGINES", "python").split(",") if e.strip()]
RUST_TIMEOUT_SECONDS = 90


def _plain_url(url: str) -> str:
    return url.replace("postgresql+psycopg://", "postgresql://")


@pytest.fixture(scope="session", autouse=True)
def _parity_database_ready():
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
    yield


@pytest.fixture(autouse=True)
def _clean_tables():
    with sa_engine.begin() as conn:
        tables = [
            r[0]
            for r in conn.execute(
                text("SELECT tablename FROM pg_tables WHERE schemaname='public' AND tablename <> 'alembic_version'")
            )
        ]
        conn.execute(text(f"TRUNCATE {', '.join(tables)} CASCADE"))
    yield


@pytest.fixture
def db():
    session = SessionLocal()
    yield session
    session.close()


class MockGemini:
    def __init__(self):
        self.http = httpx.Client(base_url=MOCK_URL, timeout=10)

    def reset(self, scenario: dict) -> None:
        self.http.post("/_control/reset", json=scenario).raise_for_status()

    def requests(self, kind: str | None = None) -> list[dict]:
        reqs = self.http.get("/_control/requests").json()
        return [r for r in reqs if kind is None or r.get("kind") == kind]


@pytest.fixture
def mock():
    return MockGemini()


@pytest.fixture(params=ENGINES)
def engine(request):
    return request.param


def wav_bytes(seconds: float = 2.0, rate: int = 16000) -> bytes:
    buf = io.BytesIO()
    with wave.open(buf, "wb") as w:
        w.setnchannels(1)
        w.setsampwidth(2)
        w.setframerate(rate)
        w.writeframes(b"\x00\x00" * int(seconds * rate))
    return buf.getvalue()


def seed_meeting(db, members: list[dict]) -> Meeting:
    """members: {"name": ..., "email": ...} (punya akun) atau {"email": ...} (tamu tanpa akun)."""
    organizer = User(email=f"org-{uuid.uuid4().hex[:6]}@kioku.test", name="Budi Organizer", password_hash="x")
    db.add(organizer)
    db.flush()
    meeting = Meeting(
        organizer_id=organizer.id,
        title="Rapat Paritas",
        scheduled_at=datetime.now(timezone.utc) - timedelta(hours=1),
    )
    db.add(meeting)
    db.flush()
    db.add(MeetingParticipant(meeting_id=meeting.id, user_id=organizer.id, email=organizer.email, role=ParticipantRole.organizer))
    for m in members:
        user_id = None
        if m.get("name"):
            user = User(email=m["email"], name=m["name"], password_hash="x")
            db.add(user)
            db.flush()
            user_id = user.id
        db.add(MeetingParticipant(meeting_id=meeting.id, user_id=user_id, email=m["email"], role=ParticipantRole.peserta))
    db.commit()
    return meeting


def seed_recording(db, meeting: Meeting, filename: str, data: bytes) -> Recording:
    key = f"recordings/{meeting.id}/{uuid.uuid4().hex}.{filename.rsplit('.', 1)[-1]}"
    get_minio_client().put_object(Bucket=settings.MINIO_BUCKET, Key=key, Body=data)
    rec = Recording(meeting_id=meeting.id, file_url=key, size=len(data), processing_status=ProcessingStatus.queued)
    db.add(rec)
    db.commit()
    return rec


def run_engine(engine: str, recording: Recording) -> None:
    if engine == "python":
        from app.tasks.process_recording import process_recording_task

        # apply() = eager: retry Celery dijalankan langsung tanpa jeda.
        process_recording_task.apply(args=[str(recording.id), str(recording.meeting_id)])
        return
    if engine == "rust":
        deadline = time.monotonic() + RUST_TIMEOUT_SECONDS
        while time.monotonic() < deadline:
            with SessionLocal() as s:
                rec = s.get(Recording, recording.id)
                if rec.processing_status in (ProcessingStatus.completed, ProcessingStatus.failed) and rec.pipeline_locked_until is None:
                    return
            time.sleep(0.5)
        raise AssertionError(f"worker Rust tidak menyelesaikan rekaman dalam {RUST_TIMEOUT_SECONDS} dtk")
    raise ValueError(engine)

"""Harness paritas Tahap 5 (rekaman + sesi rekam langsung): seed rekaman/sesi/potongan, snapshot
tabel rekaman + objek MinIO, lalu bandingkan FastAPI (acuan) dengan gateway native.

Memakai ulang `parity/meetings/mhelpers.py` (seed meeting, normalisasi, Mailhog). Nama modul
sengaja bukan `helpers`/`mhelpers` supaya tidak bentrok bila beberapa folder jalan bersama.
"""
import hashlib
import importlib.util
import json
import sys
import time
from datetime import timedelta
from pathlib import Path

from sqlalchemy import text

if "mhelpers" not in sys.modules:
    _spec = importlib.util.spec_from_file_location("mhelpers", "/app/parity/meetings/mhelpers.py")
    sys.modules["mhelpers"] = importlib.util.module_from_spec(_spec)
    _spec.loader.exec_module(sys.modules["mhelpers"])

from mhelpers import (  # noqa: E402
    SEED_TIME, CanonResponse, Norm, U, Req, add_item, add_meeting, add_notulen, db_snapshot, diff, mail_marker,
    new_mails, mail_snapshot, next_ip, pid, purge_python_tasks, response_snapshot, seed, send, sid, ts_norm,
    truncate_all,
)

AUDIO = Path("/app/parity/oracle/audio")
PREFIXES = ("recordings/", "recording-sessions/")


def audio(name: str) -> bytes:
    return (AUDIO / name).read_bytes()


# ---- storage ------------------------------------------------------------------------------------


def _storage():
    from app.services import storage

    return storage


def clear_objects() -> None:
    for p in PREFIXES:
        _storage().delete_prefix(p)


def put_object(key: str, data: bytes) -> None:
    _storage().put_bytes(key, data)


def objects_snapshot(norm) -> list:
    from app.config import settings

    storage = _storage()
    client = storage.get_minio_client()
    out = []
    for p in PREFIXES:
        for key, size in storage.list_objects(p):
            obj = client.get_object(Bucket=settings.MINIO_BUCKET, Key=key)
            out.append([norm.value(key), size, obj.get("ContentType"), hashlib.sha256(obj["Body"].read()).hexdigest()])
    return sorted(out, key=str)


# ---- seed ---------------------------------------------------------------------------------------


def add_recording(db, meeting_key, *, status="completed", key=None, data=None, size=None, deleted_audio=False,
                  uploaded_days_ago=0, steps=None, error=None):
    """Baris rekaman (+ objeknya kalau `data` diberikan). Status aktif dikunci jauh ke depan supaya
    worker pipeline Rust (kalau kebetulan jalan) tidak mengambilnya."""
    key = key or f"recordings/{sid(meeting_key)}/{sid('obj:' + meeting_key)}.m4a"
    if data is not None:
        put_object(key, data)
    db.execute(text(
        "INSERT INTO recordings (id, meeting_id, file_url, duration, size, uploaded_at, processing_status,"
        " processing_steps, error_message, audio_deleted_at, pipeline_locked_until)"
        " VALUES (:id, :m, :k, 12.5, :sz, :u, CAST(:s AS processingstatus), CAST(:steps AS jsonb), :err, :del,"
        " CASE WHEN :active THEN now() + interval '1 hour' END)"
    ), dict(id=sid(f"rec:{meeting_key}"), m=sid(meeting_key), k=key, sz=size if size is not None else len(data or b"x"),
            u=SEED_TIME - timedelta(days=uploaded_days_ago), s=status, steps=json.dumps(steps) if steps else None,
            err=error, active=status in ("queued", "transcribing", "diarizing", "extracting"),
            **{"del": SEED_TIME if deleted_audio else None}))
    return key


def add_session(db, meeting_key, skey="s1", *, status="recording", chunks=(), chunk_count=None, error=None,
                mime="audio/webm", data=b"\x1aE\xdf\xa3chunk"):
    sess = sid(f"sess:{meeting_key}:{skey}")
    db.execute(text(
        "INSERT INTO recording_sessions (id, meeting_id, user_id, mime_type, status, chunk_count, last_activity_at,"
        " error_message, created_at, finished_at) VALUES (:id, :m, (SELECT organizer_id FROM meetings WHERE id = :m),"
        " :mime, :st, :cc, :t, :err, :t, :fin)"
    ), dict(id=sess, m=sid(meeting_key), mime=mime, st=status, cc=len(chunks) if chunk_count is None else chunk_count,
            t=SEED_TIME, err=error, fin=SEED_TIME if status in ("failed", "finalized", "abandoned") else None))
    for i in chunks:
        put_object(f"recording-sessions/{sess}/{i:06d}", data + bytes([i]))
    return sess


def session_id(meeting_key, skey="s1"):
    return sid(f"sess:{meeting_key}:{skey}")


# ---- snapshot -----------------------------------------------------------------------------------


def rec_snapshot(db, norm) -> dict:
    db.rollback()

    def n(v):
        if v is None:
            return None
        if hasattr(v, "isoformat") and hasattr(v, "tzinfo"):
            return ts_norm(v)
        if hasattr(v, "hex") and len(str(v)) == 36:
            return norm.uuid(str(v))
        return norm.value(v)

    tables = {
        "recordings": "SELECT m.title, r.file_url, r.duration, r.size, r.uploaded_at, r.processing_status::text,"
                      " r.processing_steps::text, r.error_message, r.audio_deleted_at FROM recordings r"
                      " JOIN meetings m ON m.id = r.meeting_id ORDER BY m.title",
        "sessions": "SELECT m.title, s.mime_type, s.status, s.chunk_count, s.error_message, s.last_activity_at,"
                    " s.finished_at, s.user_id FROM recording_sessions s JOIN meetings m ON m.id = s.meeting_id"
                    " ORDER BY m.title, s.created_at, s.status",
        "summaries": "SELECT m.title, s.tldr FROM summaries s JOIN meetings m ON m.id = s.meeting_id ORDER BY m.title",
        "transcripts": "SELECT m.title FROM transcripts t JOIN meetings m ON m.id = t.meeting_id ORDER BY m.title",
    }
    out = {}
    for name, sql in tables.items():
        out[name] = [[n(v) for v in r.values()] for r in db.execute(text(sql)).mappings()]
    db.rollback()
    return out


def run_on(client, db, users, reqs, setup=None) -> dict:
    truncate_all()
    clear_objects()
    seed(db, users)
    if setup:
        setup(db)
        db.commit()
    purge_python_tasks()  # finish Python mengantre finalize ke Celery; tidak ada worker di test ini
    norm = Norm(users)
    ip = next_ip()
    marker = mail_marker()
    responses = []
    for r in reqs:
        r = r() if callable(r) else r
        responses.append(response_snapshot(CanonResponse(send(client, r, ip)), norm))
    time.sleep(0.1)
    return {"responses": responses, "db": db_snapshot(db, norm), "rec": rec_snapshot(db, norm),
            "objects": objects_snapshot(norm), "mail": mail_snapshot(new_mails(marker), norm)}


def check(http, db, users, reqs, setup=None) -> dict:
    reqs = reqs if isinstance(reqs, list) else [reqs]
    want = run_on(http["direct"], db, users, reqs, setup)
    got = run_on(http["native"], db, users, reqs, setup)
    if got != want:
        raise AssertionError("native ≠ FastAPI:\n" + "\n".join(diff(want, got)[:15]))
    return want


__all__ = ["U", "Req", "sid", "pid", "check", "add_meeting", "add_item", "add_notulen", "add_recording", "add_session",
           "session_id", "audio", "put_object"]

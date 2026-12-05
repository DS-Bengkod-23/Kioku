"""Pekerjaan latar rekam langsung (rewrite Tahap 5): finalize (gabung potongan → ffmpeg → rekaman
`queued`), sweep (sesi terlantar, sesi gagal kedaluwarsa) dan hapus audio otomatis.

Hasil yang diharapkan sama untuk kedua engine. Python dijalankan in-process (task Celery /
fungsi service), Rust ditunggu dari worker `parity-rust` (kelompok `recordings` aktif, sweep tiap
menit). Hapus audio otomatis hanya ada di Rust.
"""
import re
import subprocess
import tempfile
import time
import uuid

import pytest
from sqlalchemy import text

from app.services import storage

RUST_TIMEOUT_SECONDS = 90
# Sweep Rust jalan saat start lalu tiap RECORDING_SWEEP_INTERVAL_MINUTES (1 menit di parity-rust).
RUST_SWEEP_TIMEOUT_SECONDS = 150
ACTIVE_LOCK = "now() + interval '1 hour'"  # rekaman "sedang diproses" yang tidak disentuh worker pipeline


def webm_bytes(seconds: float = 3.0) -> bytes:
    with tempfile.TemporaryDirectory() as d:
        out = f"{d}/a.webm"
        subprocess.run(
            ["ffmpeg", "-y", "-loglevel", "error", "-f", "lavfi", "-i", f"sine=frequency=440:duration={seconds}",
             "-c:a", "libopus", "-f", "webm", out],
            check=True,
        )
        return open(out, "rb").read()


def split(data: bytes, parts: int) -> list[bytes]:
    step = -(-len(data) // parts)
    return [data[i:i + step] for i in range(0, len(data), step)]


def q(db, sql, **params):
    return db.execute(text(sql), params)


def meeting(db) -> uuid.UUID:
    user, mid = uuid.uuid4(), uuid.uuid4()
    q(db, "INSERT INTO users (id, email, name, auth_provider, role, created_at, email_verified_at)"
          " VALUES (:u, :e, 'Org', 'local', 'user', now(), now())", u=user, e=f"org-{user.hex[:8]}@kioku.test")
    q(db, "INSERT INTO meetings (id, organizer_id, title, scheduled_at, status, created_at, duration_minutes,"
          " attendance_locked) VALUES (:m, :u, 'Rapat Rekam', now(), 'scheduled', now(), 60, false)", m=mid, u=user)
    q(db, "INSERT INTO meeting_participants (id, meeting_id, user_id, email, role) VALUES (:p, :m, :u, 'o@x.test',"
          " 'organizer')", p=uuid.uuid4(), m=mid, u=user)
    db.commit()
    return mid


def session(db, mid, status, chunks: dict[int, bytes], chunk_count=None, idle_minutes=0, finished_hours=None):
    sid = uuid.uuid4()
    # potongan dulu: worker Rust bisa langsung mengambil sesi `finalizing` begitu barisnya ada
    for i, data in chunks.items():
        storage.put_bytes(f"recording-sessions/{sid}/{i:06d}", data)
    q(db, "INSERT INTO recording_sessions (id, meeting_id, user_id, mime_type, status, chunk_count, last_activity_at,"
          " created_at, finished_at) VALUES (:s, :m, (SELECT organizer_id FROM meetings WHERE id = :m), 'audio/webm',"
          " :st, :cc, now() - make_interval(mins => :idle), now(),"
          " CASE WHEN CAST(:fh AS int) IS NULL THEN NULL ELSE now() - make_interval(hours => CAST(:fh AS int)) END)",
      s=sid, m=mid, st=status, cc=len(chunks) if chunk_count is None else chunk_count, idle=idle_minutes,
      fh=finished_hours)
    db.commit()
    return sid


def state(db, sid):
    db.rollback()
    r = q(db, "SELECT status, chunk_count, error_message, finished_at, finalize_locked_until FROM recording_sessions"
              " WHERE id = :s", s=sid).mappings().one()
    db.rollback()
    return dict(r)


def chunk_keys(sid):
    return [k for k, _ in storage.list_objects(f"recording-sessions/{sid}/")]


def finalize(engine, db, sid):
    if engine == "python":
        from app.tasks.recording_session import finalize_recording_session_task

        finalize_recording_session_task.apply(args=[str(sid)])
        return
    deadline = time.monotonic() + RUST_TIMEOUT_SECONDS
    while time.monotonic() < deadline:
        s = state(db, sid)
        if s["status"] != "finalizing" and s["finalize_locked_until"] is None:
            return
        time.sleep(0.5)
    raise AssertionError(f"worker Rust tidak memfinalisasi sesi dalam {RUST_TIMEOUT_SECONDS} dtk")


def recording_of(db, mid):
    db.rollback()
    r = q(db, "SELECT file_url, size, duration, processing_status::text AS status FROM recordings WHERE meeting_id = :m",
          m=mid).mappings().one_or_none()
    db.rollback()
    return dict(r) if r else None


# ---- finalize ----------------------------------------------------------------------------------


def test_finalize_merges_chunks_into_m4a(db, engine):
    mid = meeting(db)
    sid = session(db, mid, "finalizing", dict(enumerate(split(webm_bytes(3.0), 3))))
    finalize(engine, db, sid)
    s = state(db, sid)
    assert (s["status"], s["error_message"], s["chunk_count"]) == ("finalized", None, 3)
    assert s["finished_at"] is not None
    assert chunk_keys(sid) == []
    rec = recording_of(db, mid)
    assert re.fullmatch(rf"recordings/{mid}/[0-9a-f-]{{36}}\.m4a", rec["file_url"]), rec["file_url"]
    # versi ffmpeg kedua image berbeda: durasi AAC dibandingkan dengan toleransi kecil
    assert abs(rec["duration"] - 3.0) < 0.15, rec["duration"]
    stored = dict(storage.list_objects(f"recordings/{mid}/"))
    assert stored == {rec["file_url"]: rec["size"]}
    db.rollback()
    assert q(db, "SELECT attendance_locked FROM meetings WHERE id = :m", m=mid).scalar() is True


def test_finalize_missing_chunk_fails_and_keeps_chunks(db, engine):
    mid = meeting(db)
    parts = split(webm_bytes(), 3)
    sid = session(db, mid, "finalizing", {0: parts[0], 1: parts[1]}, chunk_count=3)
    finalize(engine, db, sid)
    s = state(db, sid)
    assert (s["status"], s["error_message"]) == (
        "failed", "Potongan rekaman ke-2 tidak ditemukan di penyimpanan. Rekam ulang atau hubungi admin.")
    assert s["finished_at"] is not None and len(chunk_keys(sid)) == 2
    assert recording_of(db, mid) is None


def test_finalize_garbage_reports_ffmpeg_error(db, engine):
    mid = meeting(db)
    sid = session(db, mid, "finalizing", {0: b"bukan audio sama sekali"})
    finalize(engine, db, sid)
    s = state(db, sid)
    assert s["status"] == "failed" and s["error_message"].startswith("Konversi audio gagal: "), s
    assert len(chunk_keys(sid)) == 1 and recording_of(db, mid) is None


def test_finalize_refuses_while_previous_recording_processing(db, engine):
    mid = meeting(db)
    q(db, "INSERT INTO recordings (id, meeting_id, file_url, size, uploaded_at, processing_status, pipeline_locked_until)"
          f" VALUES (:r, :m, 'recordings/lama.mp3', 1, now(), 'transcribing', {ACTIVE_LOCK})", r=uuid.uuid4(), m=mid)
    db.commit()
    sid = session(db, mid, "finalizing", {0: webm_bytes(1.0)})
    finalize(engine, db, sid)
    s = state(db, sid)
    assert (s["status"], s["error_message"]) == ("failed", (
        "Rekaman sebelumnya masih diproses AI (status: transcribing). Tunggu sampai selesai atau gagal sebelum"
        " mengganti/menghapus rekaman ini."))
    assert recording_of(db, mid)["file_url"] == "recordings/lama.mp3"


# ---- sweep -------------------------------------------------------------------------------------


def test_sweep_abandoned_and_expired_sessions(db, engine):
    whole = split(webm_bytes(2.0), 2)
    m_gap, m_empty, m_fresh = meeting(db), meeting(db), meeting(db)
    gap = session(db, m_gap, "recording", {0: whole[0], 1: whole[1], 3: b"setelah celah"}, idle_minutes=30)
    empty = session(db, m_empty, "recording", {}, idle_minutes=30)
    fresh = session(db, m_fresh, "recording", {0: whole[0]}, idle_minutes=1)
    old_failed = session(db, m_fresh, "failed", {0: b"x"}, idle_minutes=26 * 60, finished_hours=25)
    young_failed = session(db, m_empty, "failed", {0: b"x"}, idle_minutes=60, finished_hours=1)

    if engine == "python":
        from app.services import recording_session as svc

        queued = svc.sweep_abandoned_sessions(db)
        svc.cleanup_expired_failed_sessions(db)
        assert queued == [gap]
        finalize("python", db, gap)
    else:
        deadline = time.monotonic() + RUST_SWEEP_TIMEOUT_SECONDS
        while time.monotonic() < deadline:
            if state(db, gap)["status"] == "finalized" and state(db, old_failed)["status"] == "abandoned":
                break
            time.sleep(1)

    g = state(db, gap)
    assert (g["status"], g["chunk_count"], g["error_message"]) == ("finalized", 2, None)
    assert recording_of(db, m_gap)["file_url"].endswith(".m4a")
    e = state(db, empty)
    assert (e["status"], e["error_message"]) == ("abandoned", "Sesi terlantar tanpa potongan yang dapat dipakai.")
    assert state(db, fresh)["status"] == "recording" and len(chunk_keys(fresh)) == 1
    assert state(db, old_failed)["status"] == "abandoned" and chunk_keys(old_failed) == []
    assert state(db, young_failed)["status"] == "failed" and len(chunk_keys(young_failed)) == 1


def test_audio_deleted_after_retention(db, engine):
    if engine == "python":
        pytest.skip("hapus audio otomatis hanya dijalankan worker Rust")
    cases = {}
    for status, days in [("completed", 31), ("failed", 31), ("completed", 29), ("extracting", 31)]:
        mid = meeting(db)
        key = f"recordings/{mid}/{uuid.uuid4()}.mp3"
        storage.put_bytes(key, b"audio")
        lock = ACTIVE_LOCK if status == "extracting" else "NULL"
        q(db, "INSERT INTO recordings (id, meeting_id, file_url, size, uploaded_at, processing_status,"
              f" pipeline_locked_until) VALUES (:r, :m, :k, 5, now() - make_interval(days => :d),"
              f" CAST(:s AS processingstatus), {lock})", r=uuid.uuid4(), m=mid, k=key, d=days, s=status)
        db.commit()
        cases[key] = status != "extracting" and days == 31

    def deleted(key):
        db.rollback()
        v = q(db, "SELECT audio_deleted_at FROM recordings WHERE file_url = :k", k=key).scalar()
        db.rollback()
        return v is not None

    deadline = time.monotonic() + RUST_SWEEP_TIMEOUT_SECONDS
    while time.monotonic() < deadline and not all(deleted(k) for k, want in cases.items() if want):
        time.sleep(1)
    for key, want in cases.items():
        assert deleted(key) == want, key
        assert (dict(storage.list_objects(key)) == {}) == want, key

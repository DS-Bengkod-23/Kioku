"""Kolom antrean di `recordings` untuk worker Rust (rewrite Tahap 1).

Worker Rust memakai tabel recordings sebagai antrean: jumlah percobaan, kapan
boleh dicoba lagi (backoff), dan sampai kapan sebuah rekaman "dikunci" worker
(lease; kalau worker mati, kunci habis dan rekaman diambil ulang).
"""
from sqlalchemy import text

from app.models.recording import ProcessingStatus, Recording


def test_new_recording_starts_with_empty_pipeline_state(db_session, make_user, make_meeting):
    meeting = make_meeting(make_user())
    rec = Recording(meeting_id=meeting.id, file_url="a.m4a", size=1, processing_status=ProcessingStatus.queued)
    db_session.add(rec)
    db_session.commit()
    db_session.refresh(rec)

    assert rec.pipeline_attempts == 0
    assert rec.pipeline_next_attempt_at is None
    assert rec.pipeline_locked_until is None


def test_pipeline_attempts_has_database_default(db_session, make_user, make_meeting):
    # Worker Rust dan baris lama (dibuat sebelum migrasi) bergantung pada default
    # di level database, bukan default ORM Python.
    meeting = make_meeting(make_user())
    db_session.execute(
        text(
            "INSERT INTO recordings (id, meeting_id, file_url, size, processing_status, uploaded_at) "
            "VALUES (gen_random_uuid(), :m, 'b.m4a', 1, 'queued', now())"
        ),
        {"m": meeting.id},
    )
    attempts = db_session.execute(
        text("SELECT pipeline_attempts FROM recordings WHERE file_url = 'b.m4a'")
    ).scalar_one()
    assert attempts == 0
